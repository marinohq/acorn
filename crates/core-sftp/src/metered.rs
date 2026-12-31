//! Ends the line when a server sends a listing that doesn't end.

use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Bytes that may still arrive while listings run. Without one there is no limit.
#[derive(Default)]
pub(crate) struct Allowance(Mutex<State>);

#[derive(Default)]
struct State {
    listings: usize,
    left: u64,
}

impl Allowance {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The limit counts until the result is dropped. Listings at the same time add up.
    pub(crate) fn start(&self, bytes: u64) -> Listing<'_> {
        let mut state = self.state();
        if state.listings == 0 {
            state.left = 0;
        }
        state.listings += 1;
        state.left = state.left.saturating_add(bytes);
        Listing(self)
    }

    fn take(&self, bytes: usize) -> io::Result<()> {
        let mut state = self.state();
        if state.listings > 0 {
            state.left = state
                .left
                .checked_sub(bytes as u64)
                .ok_or_else(|| io::Error::other("the listing is too long"))?;
        }
        Ok(())
    }
}

pub(crate) struct Listing<'a>(&'a Allowance);

impl Drop for Listing<'_> {
    fn drop(&mut self) {
        self.0.state().listings -= 1;
    }
}

pub(crate) struct Metered<S> {
    stream: S,
    allowance: Arc<Allowance>,
}

impl<S> Metered<S> {
    pub(crate) fn new(stream: S, allowance: Arc<Allowance>) -> Self {
        Self { stream, allowance }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Metered<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        let read = Pin::new(&mut self.stream).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = &read {
            self.allowance.take(buf.filled().len() - before)?;
        }
        read
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Metered<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
