//! Terminal output from the SSH shell to the webview.
//!
//! Output travels as raw bytes, not JSON. The first bytes after a quiet moment go out
//! at once, so an echoed keystroke isn't held back; a burst is batched. The webview
//! reports what it has drawn, and we stop reading from the server while it is behind.
//! That keeps memory bounded and lets Ctrl+C take effect quickly during a flood.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use core_ssh::ShellEvent;
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::{Notify, mpsc};
use tokio::time::Instant;

use crate::TerminalEventDto;

const BATCH_WINDOW: Duration = Duration::from_millis(5);
const MAX_BATCH: usize = 64 * 1024;
/// Stop reading from the server once this much output hasn't been drawn yet.
const MAX_UNDRAWN: usize = 512 * 1024;

/// Sends one session's events to the webview: output raw, everything else as JSON.
#[derive(Clone)]
pub(crate) struct EventSink(Channel<InvokeResponseBody>);

impl EventSink {
    pub(crate) fn new(channel: Channel<InvokeResponseBody>) -> Self {
        Self(channel)
    }

    /// Returns `false` once the webview is gone.
    pub(crate) fn event(&self, event: &TerminalEventDto) -> bool {
        serde_json::to_string(event)
            .is_ok_and(|json| self.0.send(InvokeResponseBody::Json(json)).is_ok())
    }

    fn output(&self, bytes: Vec<u8>) -> bool {
        self.0.send(InvokeResponseBody::Raw(bytes)).is_ok()
    }
}

/// How much output the webview still has to draw.
#[derive(Default)]
pub(crate) struct FlowControl {
    undrawn: AtomicUsize,
    drained: Notify,
    released: AtomicBool,
}

impl FlowControl {
    /// The webview has drawn `bytes`.
    pub(crate) fn ack(&self, bytes: usize) {
        let _ = self
            .undrawn
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                Some(n.saturating_sub(bytes))
            });
        self.drained.notify_one();
    }

    /// The tab is closed: nobody will acknowledge output any more, so stop waiting for it.
    pub(crate) fn release(&self) {
        self.released.store(true, Ordering::Release);
        self.drained.notify_one();
    }

    fn sent(&self, bytes: usize) {
        self.undrawn.fetch_add(bytes, Ordering::AcqRel);
    }

    async fn wait_for_room(&self) {
        while self.undrawn.load(Ordering::Acquire) >= MAX_UNDRAWN
            && !self.released.load(Ordering::Acquire)
        {
            self.drained.notified().await;
        }
    }
}

/// Forward shell events until the session or the webview is gone.
pub(crate) async fn pump(
    mut events: mpsc::Receiver<ShellEvent>,
    sink: EventSink,
    flow: Arc<FlowControl>,
) {
    let mut pending: Vec<u8> = Vec::new();
    let now = Instant::now();
    let mut last_flush = now.checked_sub(BATCH_WINDOW).unwrap_or(now);
    let mut exited = false;
    loop {
        flow.wait_for_room().await;
        let next = if pending.is_empty() {
            events.recv().await
        } else {
            // Holding a batch: wait for more only until its window ends.
            let Ok(ev) = tokio::time::timeout_at(last_flush + BATCH_WINDOW, events.recv()).await
            else {
                if !flush(&mut pending, &sink, &flow) {
                    return;
                }
                last_flush = Instant::now();
                continue;
            };
            ev
        };
        match next {
            Some(ShellEvent::Data(bytes) | ShellEvent::Stderr(bytes)) => {
                pending.extend_from_slice(&bytes);
                if pending.len() >= MAX_BATCH || last_flush.elapsed() >= BATCH_WINDOW {
                    if !flush(&mut pending, &sink, &flow) {
                        return;
                    }
                    last_flush = Instant::now();
                }
            }
            Some(ShellEvent::Exit(code)) => {
                exited = true;
                if !flush(&mut pending, &sink, &flow)
                    || !sink.event(&TerminalEventDto::Exit { code })
                {
                    return;
                }
            }
            Some(ShellEvent::Closed) | None => {
                flush(&mut pending, &sink, &flow);
                sink.event(&TerminalEventDto::Closed {
                    reason: if exited {
                        "session ended"
                    } else {
                        "connection lost"
                    }
                    .to_owned(),
                    lost: !exited,
                });
                return;
            }
        }
    }
}

fn flush(pending: &mut Vec<u8>, sink: &EventSink, flow: &FlowControl) -> bool {
    if pending.is_empty() {
        return true;
    }
    flow.sent(pending.len());
    sink.output(std::mem::take(pending))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::sync::Mutex;

    use super::*;

    type Seen = Arc<Mutex<Vec<InvokeResponseBody>>>;

    fn sink() -> (EventSink, Seen) {
        let seen = Seen::default();
        let log = Arc::clone(&seen);
        let channel = Channel::new(move |body| {
            log.lock().unwrap().push(body);
            Ok(())
        });
        (EventSink::new(channel), seen)
    }

    fn raw(seen: &Seen) -> Vec<Vec<u8>> {
        let seen = seen.lock().unwrap();
        seen.iter()
            .filter_map(|b| match b {
                InvokeResponseBody::Raw(b) => Some(b.clone()),
                InvokeResponseBody::Json(_) => None,
            })
            .collect()
    }

    fn last_json(seen: &Seen) -> serde_json::Value {
        match seen.lock().unwrap().last() {
            Some(InvokeResponseBody::Json(s)) => serde_json::from_str(s).unwrap(),
            other => panic!("expected JSON, got {other:?}"),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_echo_is_sent_at_once_and_a_burst_is_batched() {
        let (tx, rx) = mpsc::channel(64);
        let (sink, seen) = sink();
        let task = tokio::spawn(pump(rx, sink, Arc::default()));
        let start = Instant::now();
        tx.send(ShellEvent::Data(b"a".to_vec())).await.unwrap();
        while raw(&seen).is_empty() {
            tokio::task::yield_now().await;
        }
        assert_eq!(start.elapsed(), Duration::ZERO, "a lone echo must not wait");

        for _ in 0..20 {
            tx.send(ShellEvent::Data(b"b".to_vec())).await.unwrap();
        }
        drop(tx);
        task.await.unwrap();
        assert_eq!(raw(&seen), [b"a".to_vec(), vec![b'b'; 20]]);
    }

    #[tokio::test(start_paused = true)]
    async fn reading_stops_until_the_webview_catches_up() {
        let (tx, rx) = mpsc::channel(4);
        let (sink, seen) = sink();
        let flow = Arc::new(FlowControl::default());
        tokio::spawn(pump(rx, sink, Arc::clone(&flow)));
        let chunk = vec![0u8; MAX_BATCH];
        let flood = tokio::spawn(async move {
            for _ in 0..32 {
                tx.send(ShellEvent::Data(chunk.clone())).await.unwrap();
            }
        });
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(raw(&seen).len(), MAX_UNDRAWN / MAX_BATCH);
        assert!(
            !flood.is_finished(),
            "the server must feel the backpressure"
        );

        flow.ack(MAX_BATCH);
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(raw(&seen).len(), MAX_UNDRAWN / MAX_BATCH + 1);

        // A closed tab never acknowledges again; the session must still wind down.
        flow.release();
        flood.await.unwrap();
    }

    #[tokio::test]
    async fn a_lost_connection_is_told_apart_from_a_finished_shell() {
        for (exit, lost) in [(true, false), (false, true)] {
            let (tx, rx) = mpsc::channel(4);
            let (sink, seen) = sink();
            if exit {
                tx.send(ShellEvent::Exit(0)).await.unwrap();
            }
            tx.send(ShellEvent::Closed).await.unwrap();
            pump(rx, sink, Arc::default()).await;
            assert_eq!(last_json(&seen)["lost"], lost);
        }
    }
}
