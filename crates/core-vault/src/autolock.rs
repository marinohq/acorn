//! Pure, clock-injected auto-lock state machine.
//!
//! Spawns no threads and never calls `Instant::now()` internally, making idle, sleep, and
//! screen-lock policies trivial to test deterministically.

use std::time::{Duration, Instant, SystemTime};

/// How far the calendar may run ahead of the monotonic clock before it means the computer slept.
/// Clock corrections are smaller.
const SLEPT: Duration = Duration::from_secs(60);

/// Tracks inactivity and OS power/lock events to decide when an unlocked vault should be locked.
#[derive(Clone, Copy, Debug)]
pub struct AutoLock {
    idle_timeout: Duration,
    last_activity: Instant,
    locked: bool,
    /// Both clocks at the last look.
    seen: Option<(Instant, SystemTime)>,
}

impl AutoLock {
    /// Create a new unlocked auto-lock state machine starting at `now`.
    #[must_use]
    pub fn new(idle_timeout: Duration, now: Instant) -> Self {
        Self {
            idle_timeout,
            last_activity: now,
            locked: false,
            seen: None,
        }
    }

    /// Configured inactivity timeout.
    #[must_use]
    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    /// Update the inactivity timeout.
    pub fn set_idle_timeout(&mut self, timeout: Duration) {
        self.idle_timeout = timeout;
    }

    /// Record user activity at `now`.
    ///
    /// If the state machine has already latched into the locked state (e.g. via
    /// [`Self::on_system_sleep`] or [`Self::on_screen_lock`]), `touch` does not unlock it.
    pub fn touch(&mut self, now: Instant) {
        if !self.locked && now > self.last_activity {
            self.last_activity = now;
        }
    }

    /// Return `true` if the vault should be locked at `now`.
    #[must_use]
    pub fn should_lock(&self, now: Instant) -> bool {
        self.locked || now.saturating_duration_since(self.last_activity) >= self.idle_timeout
    }

    /// Notice a sleep nobody announced. The monotonic clock stands still while the computer
    /// sleeps (on Linux and macOS), so an idle timeout alone would never see it. Call it regularly.
    pub fn notice_sleep(&mut self, now: Instant, calendar: SystemTime) {
        if let Some((then, date)) = self.seen.replace((now, calendar)) {
            let awake = now.saturating_duration_since(then);
            // The calendar was set back: that says nothing.
            let passed = calendar.duration_since(date).unwrap_or_default();
            if passed > awake + SLEPT {
                self.on_system_sleep();
            }
        }
    }

    /// Handle an OS sleep/suspend notification: lock immediately.
    pub fn on_system_sleep(&mut self) {
        self.locked = true;
    }

    /// Handle an OS screen-lock notification: lock immediately.
    pub fn on_screen_lock(&mut self) {
        self.locked = true;
    }

    /// Explicitly latch into the locked state.
    pub fn lock_now(&mut self) {
        self.locked = true;
    }
}
