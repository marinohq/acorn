//! Predictive local echo tracker for zero-latency typing over high-latency links.

use std::collections::VecDeque;

/// A single unconfirmed predicted character awaiting server `EchoAck`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingPrediction {
    pub epoch: u64,
    pub ch: char,
}

/// Tracks printable ASCII keystrokes predicted locally before the server echoes them.
///
/// Control characters (e.g. `Ctrl+C`, `Esc`, arrows) immediately flush predictions to
/// avoid visual desync.
#[derive(Clone, Debug, Default)]
pub struct PredictionEngine {
    pending: VecDeque<PendingPrediction>,
    last_acked_epoch: u64,
}

impl PredictionEngine {
    /// Record outbound client keystroke bytes for `epoch` and return any printable
    /// characters that may be optimistically echoed locally.
    pub fn on_user_input(&mut self, epoch: u64, bytes: &[u8]) -> String {
        let mut echo = String::new();
        for &b in bytes {
            if (0x20..=0x7e).contains(&b) {
                let ch = char::from(b);
                self.pending.push_back(PendingPrediction { epoch, ch });
                echo.push(ch);
            } else {
                // Non-printable / control sequence: drop speculative predictions.
                self.pending.clear();
                echo.clear();
                break;
            }
        }
        echo
    }

    /// Confirm all predictions with `epoch <= ack_epoch`.
    pub fn on_echo_ack(&mut self, ack_epoch: u64) {
        if ack_epoch > self.last_acked_epoch {
            self.last_acked_epoch = ack_epoch;
        }
        while let Some(front) = self.pending.front() {
            if front.epoch <= self.last_acked_epoch {
                self.pending.pop_front();
            } else {
                break;
            }
        }
    }

    /// Current unconfirmed predicted characters.
    #[must_use]
    pub fn pending(&self) -> &VecDeque<PendingPrediction> {
        &self.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicts_printable_and_clears_on_ack_or_control() {
        let mut p = PredictionEngine::default();
        assert_eq!(p.on_user_input(1, b"echo "), "echo ");
        assert_eq!(p.pending().len(), 5);

        p.on_echo_ack(1);
        assert!(p.pending().is_empty());

        assert_eq!(p.on_user_input(2, b"rm"), "rm");
        assert_eq!(p.on_user_input(3, b"\x03"), ""); // Ctrl+C clears predictions
        assert!(p.pending().is_empty());
    }
}
