//! The protocol without the network: datagrams and the time go in, datagrams and
//! terminal output come out. That makes loss and reordering testable.
//!
//! Both sides number their states. Each message says "from state A to state B" and
//! which of the other side's states it has seen:
//!
//! - What we send always starts from the last state the server confirmed and carries
//!   everything typed since, so a lost datagram never loses input.
//! - What we receive is a screen change against a state the *server* picks, usually the
//!   last one we confirmed. So we keep a copy of each recent screen, apply the change to
//!   the right one, and output only the difference to what is already displayed.

use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroU16;
use std::time::{Duration, Instant};

use secrecy::ExposeSecret;
use vt100::{Parser, Screen};

use crate::MoshError;
use crate::bootstrap::MoshBootstrap;
use crate::ocb3::Aes128Ocb3;
use crate::packet::{
    DEFAULT_FRAGMENT_MTU, Direction, FragmentAssembler, Packet, compress_instruction,
    decompress_instruction, fragment_payload, open_packet, seal_packet,
};
use crate::ssp::{
    HostAction, MOSH_PROTOCOL_VERSION, TransportInstruction, UserAction, decode_host_message,
    encode_user_message,
};

/// The number that means "this side is shutting down".
const SHUTDOWN: u64 = u64::MAX;
const HEARTBEAT: Duration = Duration::from_secs(3);
const ACK_DELAY: Duration = Duration::from_millis(50);
const MIN_RESEND: Duration = Duration::from_millis(50);
const MAX_RESEND: Duration = Duration::from_secs(1);
/// "No timestamp to echo."
const NO_TIMESTAMP: u16 = u16::MAX;
/// The server falls back to a state we confirmed if we no longer have the one it used.
const MAX_SCREENS: usize = 64;
/// Cells of one screen, and of all that are kept. A cell takes 32 bytes, and a server chooses the
/// size, so without these limits the 64 screens could take gigabytes.
const MAX_CELLS: usize = 1_000_000;
const MAX_KEPT_CELLS: usize = 4 * MAX_CELLS;
/// A change from one state to another sets the size once.
const MAX_RESIZES: usize = 16;
/// Heartbeats queued while the network is away.
const MAX_IDLE_STATES: usize = 64;

/// What a received datagram led to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Received {
    /// Bytes for the terminal; may be empty.
    pub output: Vec<u8>,
    /// The remote shell has ended.
    pub ended: bool,
}

#[derive(Default)]
struct Title(Option<Vec<u8>>);

impl vt100::Callbacks for Title {
    fn set_window_title(&mut self, _: &mut Screen, title: &[u8]) {
        self.0 = Some(title.to_vec());
    }
}

/// One Mosh connection's protocol state.
pub struct Transport {
    cipher: Aes128Ocb3,
    epoch: Instant,
    /// Never repeats: it is the encryption nonce.
    next_seq: u64,
    next_fragment_id: u64,

    /// States the server hasn't confirmed, oldest first, with what each one added.
    sent: VecDeque<(u64, Option<UserAction>)>,
    confirmed: u64,
    latest: u64,
    unsent: bool,
    last_sent: Option<Instant>,
    closing: bool,

    assembler: FragmentAssembler,
    screens: BTreeMap<u64, Screen>,
    shown: Screen,
    remote: u64,
    ack_due: Option<Instant>,
    highest_seq: Option<u64>,
    remote_timestamp: Option<(u16, Instant)>,
    round_trip: Option<Duration>,
    last_heard: Option<Instant>,
}

impl Transport {
    #[must_use]
    pub fn new(bootstrap: &MoshBootstrap, cols: u16, rows: u16, now: Instant) -> Self {
        // The server's state 0 is a blank 80x24 screen, whatever size we ask for.
        let blank = Parser::new(size(24), size(80), 0).screen().clone();
        let mut transport = Self {
            cipher: Aes128Ocb3::new(bootstrap.key.expose_secret()),
            epoch: now,
            next_seq: 0,
            next_fragment_id: 0,
            sent: VecDeque::new(),
            confirmed: 0,
            latest: 0,
            unsent: false,
            last_sent: None,
            closing: false,
            assembler: FragmentAssembler::default(),
            screens: BTreeMap::from([(0, blank.clone())]),
            shown: blank,
            remote: 0,
            ack_due: None,
            highest_seq: None,
            remote_timestamp: None,
            round_trip: None,
            last_heard: None,
        };
        transport.resize(cols, rows);
        transport
    }

    pub fn keys(&mut self, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.push(UserAction::Keystroke(bytes.to_vec()));
        }
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.push(UserAction::Resize {
            width: i32::from(cols),
            height: i32::from(rows),
        });
    }

    /// Ask the server to end the session.
    pub fn close(&mut self) {
        self.closing = true;
        self.unsent = true;
    }

    /// When the server was last heard from.
    #[must_use]
    pub fn last_heard(&self) -> Option<Instant> {
        self.last_heard
    }

    fn push(&mut self, action: UserAction) {
        self.latest += 1;
        self.sent.push_back((self.latest, Some(action)));
        self.unsent = true;
    }

    fn resend_after(&self) -> Duration {
        self.round_trip.map_or(Duration::from_millis(250), |rtt| {
            (rtt * 2).clamp(MIN_RESEND, MAX_RESEND)
        })
    }

    /// When [`Self::poll`] next has something to do.
    #[must_use]
    pub fn next_wake(&self, now: Instant) -> Instant {
        let Some(last_sent) = self.last_sent else {
            return now;
        };
        if self.unsent {
            return now;
        }
        let mut wake = last_sent + HEARTBEAT;
        if self.closing || self.sent.iter().any(|(_, action)| action.is_some()) {
            wake = wake.min(last_sent + self.resend_after());
        }
        if let Some(due) = self.ack_due {
            wake = wake.min(due);
        }
        wake
    }

    /// The datagrams that are due now.
    ///
    /// # Errors
    /// [`MoshError::Compression`] if a message could not be compressed.
    pub fn poll(&mut self, now: Instant) -> Result<Vec<Vec<u8>>, MoshError> {
        if self.next_wake(now) > now {
            return Ok(Vec::new());
        }
        // The server only counts a message as a sign of life if its state is new.
        let has_input = self.sent.iter().any(|(_, action)| action.is_some());
        if !has_input && !self.closing && self.sent.len() < MAX_IDLE_STATES {
            self.latest += 1;
            self.sent.push_back((self.latest, None));
        }
        self.unsent = false;
        self.ack_due = None;
        self.last_sent = Some(now);

        let actions: Vec<UserAction> = self.sent.iter().filter_map(|(_, a)| a.clone()).collect();
        let instruction = TransportInstruction {
            protocol_version: MOSH_PROTOCOL_VERSION,
            old_num: self.confirmed,
            new_num: if self.closing { SHUTDOWN } else { self.latest },
            ack_num: self.remote,
            throwaway_num: self.confirmed,
            diff: encode_user_message(&actions),
            chaff: Vec::new(),
        };
        self.seal(&instruction, now)
    }

    fn seal(
        &mut self,
        instruction: &TransportInstruction,
        now: Instant,
    ) -> Result<Vec<Vec<u8>>, MoshError> {
        let compressed = compress_instruction(&instruction.encode())?;
        let fragment_id = self.next_fragment_id;
        self.next_fragment_id += 1;
        // Echoed once, and corrected for the time we held on to it. Anything else would
        // look like a slow network to the server, which then sends fewer updates.
        let timestamp_reply = match self.remote_timestamp.take() {
            Some((ts, at)) if now.duration_since(at) < Duration::from_secs(1) => {
                ts.wrapping_add(now.duration_since(at).as_millis() as u16)
            }
            _ => NO_TIMESTAMP,
        };
        let timestamp = self.timestamp(now);
        let fragments = fragment_payload(&compressed, DEFAULT_FRAGMENT_MTU);
        fragments
            .into_iter()
            .map(|(fragment_num, is_final, payload)| {
                let seq = self.next_seq;
                self.next_seq += 1;
                let packet = Packet {
                    direction: Direction::ClientToServer,
                    seq,
                    timestamp,
                    timestamp_reply,
                    fragment_id,
                    fragment_num,
                    is_final,
                    payload,
                };
                seal_packet(&self.cipher, &packet)
            })
            .collect()
    }

    /// Take in a datagram. Anything that isn't authentic is an error and changes nothing.
    ///
    /// # Errors
    /// [`MoshError`] if the datagram is forged, damaged or malformed.
    pub fn receive(&mut self, datagram: &[u8], now: Instant) -> Result<Received, MoshError> {
        let packet = open_packet(&self.cipher, datagram)?;
        if packet.direction != Direction::ServerToClient {
            return Err(MoshError::InvalidPacket);
        }
        // Late or replayed datagrams say nothing about timing.
        if self.highest_seq.is_none_or(|seq| packet.seq > seq) {
            self.highest_seq = Some(packet.seq);
            self.last_heard = Some(now);
            if packet.timestamp != NO_TIMESTAMP {
                self.remote_timestamp = Some((packet.timestamp, now));
            }
            if packet.timestamp_reply != NO_TIMESTAMP {
                let ms = self.timestamp(now).wrapping_sub(packet.timestamp_reply);
                if ms < 5000 {
                    let sample = Duration::from_millis(u64::from(ms));
                    self.round_trip =
                        Some(self.round_trip.map_or(sample, |rtt| (rtt * 7 + sample) / 8));
                }
            }
        }
        let Some(compressed) = self.assembler.push(&packet) else {
            return Ok(Received::default());
        };
        let instruction = TransportInstruction::decode(&decompress_instruction(&compressed)?)?;
        if instruction.protocol_version != MOSH_PROTOCOL_VERSION {
            return Err(MoshError::InvalidPacket);
        }
        self.confirm(instruction.ack_num);
        self.apply(&instruction, now)
    }

    fn confirm(&mut self, ack: u64) {
        let ack = ack.min(self.latest);
        if ack > self.confirmed {
            self.confirmed = ack;
            self.sent.retain(|(num, _)| *num > ack);
        }
    }

    fn apply(
        &mut self,
        instruction: &TransportInstruction,
        now: Instant,
    ) -> Result<Received, MoshError> {
        let mut received = Received::default();
        let ack_due = now + ACK_DELAY;
        if !instruction.diff.is_empty() {
            self.ack_due = Some(self.ack_due.map_or(ack_due, |due| due.min(ack_due)));
        }
        // Already have it, or it builds on a state we never got. Our next message says
        // which state we do have, and the server continues from there.
        if instruction.new_num <= self.remote {
            return Ok(received);
        }
        let Some(base) = self.screens.get(&instruction.old_num) else {
            return Ok(received);
        };

        let (rows, cols) = base.size();
        let mut parser = Parser::new_with_callbacks(rows, cols, 0, Title::default());
        *parser.screen_mut() = base.clone();
        let mut resizes = 0;
        for action in decode_host_message(&instruction.diff)? {
            match action {
                HostAction::HostBytes(bytes) => parser.process(&bytes),
                HostAction::Resize { width, height } => {
                    let (rows, cols) = (dimension(height)?, dimension(width)?);
                    resizes += 1;
                    if resizes > MAX_RESIZES || area((rows, cols)) > MAX_CELLS {
                        return Err(MoshError::InvalidPacket);
                    }
                    parser.set_size(rows, cols);
                }
                HostAction::EchoAck(_) => {}
            }
        }
        let screen = parser.screen().clone();
        if screen.size() == self.shown.size() {
            received.output = screen.state_diff(&self.shown).into_bytes();
        } else {
            received.output = screen.state_formatted().into_bytes();
        }
        if let Some(title) = parser.callbacks_mut().0.take() {
            received.output.extend_from_slice(b"\x1b]2;");
            let printable = title.into_iter().filter(|b| !b.is_ascii_control());
            received.output.extend(printable);
            received.output.push(0x07);
        }
        received.ended = instruction.new_num == SHUTDOWN;

        self.remote = instruction.new_num;
        self.shown = screen.clone();
        self.screens.insert(instruction.new_num, screen);
        self.screens
            .retain(|num, _| *num >= instruction.throwaway_num);
        let mut kept: usize = self.screens.values().map(|s| area(s.size())).sum();
        while self.screens.len() > MAX_SCREENS || kept > MAX_KEPT_CELLS {
            let Some((_, oldest)) = self.screens.pop_first() else {
                break;
            };
            kept -= area(oldest.size());
        }
        Ok(received)
    }

    fn timestamp(&self, now: Instant) -> u16 {
        // Wraps by design; `NO_TIMESTAMP` is reserved.
        match now.duration_since(self.epoch).as_millis() as u16 {
            NO_TIMESTAMP => 0,
            ts => ts,
        }
    }
}

fn size(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap_or(NonZeroU16::MIN)
}

fn area((rows, cols): (NonZeroU16, NonZeroU16)) -> usize {
    usize::from(rows.get()) * usize::from(cols.get())
}

/// Sizes come from the server: keep a hostile one from making us allocate gigabytes.
fn dimension(n: i32) -> Result<NonZeroU16, MoshError> {
    u16::try_from(n)
        .ok()
        .filter(|n| *n <= 2000)
        .and_then(NonZeroU16::new)
        .ok_or(MoshError::InvalidPacket)
}

#[cfg(test)]
mod tests {
    use secrecy::SecretBox;

    use super::*;

    const KEY: [u8; 16] = [0x42; 16];

    fn client(now: Instant) -> Transport {
        let bootstrap = MoshBootstrap {
            udp_port: 60001,
            key: SecretBox::new(Box::new(KEY)),
        };
        Transport::new(&bootstrap, 100, 30, now)
    }

    fn opened(datagrams: &[Vec<u8>]) -> (Packet, TransportInstruction) {
        assert_eq!(datagrams.len(), 1);
        let packet = open_packet(&Aes128Ocb3::new(&KEY), &datagrams[0]).unwrap();
        let raw = decompress_instruction(&packet.payload).unwrap();
        (packet, TransportInstruction::decode(&raw).unwrap())
    }

    fn field(tag: u8, bytes: &[u8]) -> Vec<u8> {
        let mut out = vec![tag, u8::try_from(bytes.len()).unwrap()];
        out.extend_from_slice(bytes);
        out
    }

    /// A server message: `from` -> `to`, drawing `text`.
    fn drawing(seq: u64, from: u64, to: u64, ack: u64, text: &str) -> Vec<u8> {
        let hoststring = field((4 << 3) | 2, text.as_bytes());
        let diff = field((1 << 3) | 2, &field((2 << 3) | 2, &hoststring));
        message(seq, from, to, ack, diff)
    }

    /// Set the size `times` times. Both sides are between 128 and 16383.
    fn resizing(seq: u64, to: u64, side: u16, times: usize) -> Vec<u8> {
        let [low, high] = [side as u8 | 0x80, (side >> 7) as u8];
        let size = [5 << 3, low, high, 6 << 3, low, high];
        let one = field((1 << 3) | 2, &field((3 << 3) | 2, &size));
        message(seq, to - 1, to, 0, one.repeat(times))
    }

    fn message(seq: u64, from: u64, to: u64, ack: u64, diff: Vec<u8>) -> Vec<u8> {
        let instruction = TransportInstruction {
            protocol_version: MOSH_PROTOCOL_VERSION,
            old_num: from,
            new_num: to,
            ack_num: ack,
            throwaway_num: 0,
            diff,
            chaff: Vec::new(),
        };
        let packet = Packet {
            direction: Direction::ServerToClient,
            seq,
            timestamp: 7,
            timestamp_reply: NO_TIMESTAMP,
            fragment_id: seq,
            fragment_num: 0,
            is_final: true,
            payload: compress_instruction(&instruction.encode()).unwrap(),
        };
        seal_packet(&Aes128Ocb3::new(&KEY), &packet).unwrap()
    }

    /// What a terminal shows after everything the client output.
    fn shows(outputs: &[Vec<u8>]) -> String {
        let mut terminal = Parser::new(size(24), size(80), 0);
        for output in outputs {
            terminal.process(output);
        }
        terminal.screen().contents()
    }

    #[test]
    fn input_in_a_lost_datagram_is_sent_again_with_what_came_after() {
        let start = Instant::now();
        let mut c = client(start);
        c.keys(b"a");
        let _lost = c.poll(start).unwrap();
        c.keys(b"b");
        let (_, message) = opened(&c.poll(start).unwrap());
        assert_eq!((message.old_num, message.new_num), (0, 3));
        let all = [
            UserAction::Resize {
                width: 100,
                height: 30,
            },
            UserAction::Keystroke(b"a".to_vec()),
            UserAction::Keystroke(b"b".to_vec()),
        ];
        assert_eq!(message.diff, encode_user_message(&all));

        // Nothing confirmed it: it goes out again, under a fresh nonce.
        assert!(c.poll(start).unwrap().is_empty());
        let later = start + Duration::from_secs(1);
        let (again, resent) = opened(&c.poll(later).unwrap());
        assert_eq!(resent.diff, message.diff);
        assert_eq!(again.seq, 2);

        // Confirmed up to "a": only "b" is left.
        c.receive(&drawing(1, 0, 1, 2, "a"), later).unwrap();
        c.keys(b"c");
        let (_, message) = opened(&c.poll(later).unwrap());
        assert_eq!((message.old_num, message.ack_num), (2, 1));
        assert_eq!(message.diff, {
            let rest = [b"b", b"c"].map(|k| UserAction::Keystroke(k.to_vec()));
            encode_user_message(&rest)
        });
    }

    #[test]
    fn screen_changes_apply_to_the_state_they_were_made_from() {
        let now = Instant::now();
        let mut c = client(now);
        let mut out = Vec::new();
        // The server hasn't seen our confirmation of 1, so 2 also starts from 0.
        for d in [
            drawing(1, 0, 1, 0, "one"),
            drawing(2, 0, 2, 0, "one two"),
            drawing(4, 3, 4, 0, "\x1b[HXXXXX"), // builds on 3, which got lost
            drawing(2, 0, 2, 0, "one two"),     // a duplicate
            drawing(5, 2, 5, 0, " three"),
        ] {
            out.push(c.receive(&d, now).unwrap().output);
        }
        assert_eq!(shows(&out), "one two three");
        assert!(out[2].is_empty() && out[3].is_empty());
        assert_eq!(c.remote, 5);
    }

    #[test]
    fn forged_datagrams_change_nothing() {
        let now = Instant::now();
        let mut c = client(now);
        let mut forged = drawing(1, 0, 1, 0, "evil");
        *forged.last_mut().unwrap() ^= 1;
        assert!(c.receive(&forged, now).is_err());
        assert!(c.last_heard().is_none());
        // Our own message, reflected back at us.
        c.keys(b"x");
        let ours = c.poll(now).unwrap();
        assert!(c.receive(&ours[0], now).is_err());
        assert_eq!(c.remote, 0);
    }

    #[test]
    fn timestamps_are_echoed_once_and_heartbeats_are_new_states() {
        let start = Instant::now();
        let mut c = client(start);
        c.receive(&drawing(1, 0, 1, 1, "$ "), start).unwrap();
        let later = start + Duration::from_millis(100);
        let (packet, first) = opened(&c.poll(later).unwrap());
        assert_eq!(packet.timestamp_reply, 107);
        let (packet, second) = opened(&c.poll(later + HEARTBEAT).unwrap());
        assert_eq!(packet.timestamp_reply, NO_TIMESTAMP);
        assert!(second.new_num > first.new_num);
        assert!(second.diff.is_empty());
    }

    #[test]
    fn a_shutdown_ends_the_session() {
        let now = Instant::now();
        let mut c = client(now);
        assert!(
            c.receive(&drawing(1, 0, SHUTDOWN, 0, "bye"), now)
                .unwrap()
                .ended
        );
        let (_, message) = opened(&c.poll(now).unwrap());
        assert_eq!(message.ack_num, SHUTDOWN);
    }

    fn kept_cells(c: &Transport) -> usize {
        c.screens.values().map(|s| area(s.size())).sum()
    }

    /// A cell takes 32 bytes, and 64 screens are kept.
    #[test]
    fn huge_screens_do_not_pile_up() {
        let now = Instant::now();
        let mut c = client(now);
        for n in 1..=12 {
            let _ = c.receive(&resizing(n, n, 900, 1), now);
            assert!(kept_cells(&c) <= MAX_KEPT_CELLS, "{} cells", kept_cells(&c));
        }
        assert_eq!(c.remote, 12, "large screens still work");
        assert!(c.receive(&resizing(13, 13, 2000, 1), now).is_err());
        assert_eq!(c.remote, 12);
    }

    /// 100,000 of them fit into one small datagram.
    #[test]
    fn a_message_with_endless_resizes_is_refused() {
        let now = Instant::now();
        let mut c = client(now);
        assert!(c.receive(&resizing(1, 1, 200, 2_000), now).is_err());
        assert!(c.receive(&resizing(2, 1, 200, 2), now).is_ok());
        assert_eq!(c.remote, 1);
    }

    /// The server has the key, so what it sends is authentic whatever it holds. The same
    /// numbers in every run.
    #[test]
    fn nothing_a_hostile_server_draws_is_a_crash() {
        let parts: Vec<_> = "\x1b[ \x1b] \x1bP \x1b\\ \x07 \r \n \x08 \t 0 1 99999 ; ? H J r L @ \
            ?1049h ?6h \u{4f60} e\u{301}"
            .split(' ')
            .collect();
        let now = Instant::now();
        let mut x = 1_u64;
        let mut below = |n: usize| {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (x >> 33) as usize % n
        };
        let mut c = client(now);
        for n in 1..=5_000 {
            let inner = match below(10) {
                // To another size, down to a single cell.
                0 => {
                    let size = [5 << 3, 1 + below(20) as u8, 6 << 3, 1 + below(20) as u8];
                    field((3 << 3) | 2, &size)
                }
                // No message at all.
                1 => (0..below(40)).map(|_| below(256) as u8).collect(),
                _ => {
                    let text: String = (0..below(12)).map(|_| parts[below(parts.len())]).collect();
                    field((2 << 3) | 2, &field((4 << 3) | 2, text.as_bytes()))
                }
            };
            let diff = field((1 << 3) | 2, &inner);
            let _ = c.receive(&message(n, c.remote, c.remote + 1, 0, diff), now);
        }
        assert!(c.remote > 1_000, "most of it is understood: {}", c.remote);
    }
}
