//! Reconnect backoff policy and retry helper.

use std::future::Future;
use std::time::Duration;

/// Exponential backoff configuration for reconnecting dropped SSH sessions.
#[derive(Clone, Debug, PartialEq)]
pub struct ReconnectPolicy {
    /// Delay before the first retry (attempt 1).
    pub initial_delay: Duration,
    /// Upper bound on backoff delay.
    pub max_delay: Duration,
    /// Backoff multiplier applied per attempt (values `< 1.0` are clamped to `1.0`).
    pub multiplier: f64,
    /// Maximum number of retry attempts after the initial try (`None` = unlimited).
    pub max_attempts: Option<usize>,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(30),
            multiplier: 2.0,
            max_attempts: Some(5),
        }
    }
}

impl ReconnectPolicy {
    /// Compute the delay before retry `attempt` (1-based).
    ///
    /// Returns `None` if `attempt` exceeds `max_attempts` (or if `attempt == 0`).
    #[must_use]
    pub fn delay_for_attempt(&self, attempt: usize) -> Option<Duration> {
        if attempt == 0 {
            return None;
        }
        if let Some(max) = self.max_attempts
            && attempt > max
        {
            return None;
        }
        let mult = if self.multiplier.is_finite() && self.multiplier >= 1.0 {
            self.multiplier
        } else {
            1.0
        };
        let exp = i32::try_from(attempt.saturating_sub(1)).unwrap_or(i32::MAX);
        let factor = mult.powi(exp);
        let base_secs = self.initial_delay.as_secs_f64();
        let max_secs = self.max_delay.as_secs_f64();
        let raw_secs = base_secs * factor;
        let clamped = if raw_secs.is_finite() && raw_secs >= 0.0 {
            raw_secs.min(max_secs)
        } else {
            max_secs
        };
        Some(Duration::from_secs_f64(clamped))
    }
}

/// Run `connect_fn`, retrying according to `policy` while `should_retry(&err)` returns `true`.
///
/// Uses `tokio::time::sleep` between attempts.
///
/// # Errors
/// Returns the last error produced by `connect_fn` when retries are exhausted or
/// `should_retry` returns `false`.
pub async fn reconnect_with<T, E, F, Fut, P>(
    policy: &ReconnectPolicy,
    should_retry: P,
    connect_fn: F,
) -> Result<T, E>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
    P: Fn(&E) -> bool,
{
    reconnect_with_sleeper(policy, should_retry, tokio::time::sleep, connect_fn).await
}

/// Same as [`reconnect_with`], but accepts a custom `sleep_fn` for deterministic testing.
///
/// # Errors
/// Returns the last error produced by `connect_fn` when retries are exhausted or
/// `should_retry` returns `false`.
pub async fn reconnect_with_sleeper<T, E, F, Fut, P, S, SFut>(
    policy: &ReconnectPolicy,
    should_retry: P,
    mut sleep_fn: S,
    mut connect_fn: F,
) -> Result<T, E>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, E>>,
    P: Fn(&E) -> bool,
    S: FnMut(Duration) -> SFut,
    SFut: Future<Output = ()>,
{
    let mut attempt: usize = 0;
    loop {
        match connect_fn().await {
            Ok(val) => return Ok(val),
            Err(err) => {
                if !should_retry(&err) {
                    return Err(err);
                }
                attempt = attempt.saturating_add(1);
                let Some(delay) = policy.delay_for_attempt(attempt) else {
                    return Err(err);
                };
                tracing::debug!(
                    attempt,
                    delay_ms = delay.as_millis(),
                    "retrying ssh connect"
                );
                sleep_fn(delay).await;
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::ConnectError;

    #[test]
    fn backoff_schedule_caps_at_max_delay_and_respects_max_attempts() {
        let policy = ReconnectPolicy {
            initial_delay: Duration::from_millis(100),
            max_delay: Duration::from_millis(500),
            multiplier: 2.0,
            max_attempts: Some(4),
        };
        assert_eq!(policy.delay_for_attempt(0), None);
        assert_eq!(
            policy.delay_for_attempt(1),
            Some(Duration::from_millis(100))
        );
        assert_eq!(
            policy.delay_for_attempt(2),
            Some(Duration::from_millis(200))
        );
        assert_eq!(
            policy.delay_for_attempt(3),
            Some(Duration::from_millis(400))
        );
        assert_eq!(
            policy.delay_for_attempt(4),
            Some(Duration::from_millis(500))
        );
        assert_eq!(policy.delay_for_attempt(5), None);
    }

    #[test]
    fn an_odd_multiplier_never_shortens_or_breaks_the_wait() {
        let policy = |multiplier| ReconnectPolicy {
            initial_delay: Duration::from_secs(1),
            max_delay: Duration::from_secs(9),
            multiplier,
            max_attempts: None,
        };
        for multiplier in [0.0, -3.0, f64::NAN, f64::INFINITY] {
            let wait = policy(multiplier).delay_for_attempt(50);
            assert_eq!(wait, Some(Duration::from_secs(1)), "{multiplier}");
        }
        // Without a limit it goes on, however large the numbers get.
        let wait = policy(2.0).delay_for_attempt(usize::MAX);
        assert_eq!(wait, Some(Duration::from_secs(9)));
    }

    #[tokio::test]
    async fn gives_up_with_the_last_error_when_the_tries_are_used_up() {
        let policy = ReconnectPolicy {
            initial_delay: Duration::from_millis(1),
            max_delay: Duration::from_millis(1),
            multiplier: 1.0,
            max_attempts: Some(2),
        };
        let mut tries = 0;
        let result: Result<(), usize> = reconnect_with(
            &policy,
            |_| true,
            || {
                tries += 1;
                let n = tries;
                async move { Err(n) }
            },
        )
        .await;
        assert_eq!(result, Err(3));
    }

    #[tokio::test]
    async fn retries_transient_errors_until_success() {
        let policy = ReconnectPolicy {
            initial_delay: Duration::from_millis(50),
            max_delay: Duration::from_millis(200),
            multiplier: 2.0,
            max_attempts: Some(5),
        };
        let calls = Arc::new(Mutex::new(0usize));
        let sleeps = Arc::new(Mutex::new(Vec::<Duration>::new()));

        let res = reconnect_with_sleeper(
            &policy,
            ConnectError::is_retryable,
            {
                let sleeps = Arc::clone(&sleeps);
                move |d| {
                    sleeps.lock().unwrap().push(d);
                    async {}
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || {
                    let mut n = calls.lock().unwrap();
                    *n += 1;
                    let attempt = *n;
                    async move {
                        if attempt < 3 {
                            Err(ConnectError::Timeout)
                        } else {
                            Ok("connected")
                        }
                    }
                }
            },
        )
        .await;

        assert_eq!(res.unwrap(), "connected");
        assert_eq!(*calls.lock().unwrap(), 3);
        assert_eq!(
            *sleeps.lock().unwrap(),
            vec![Duration::from_millis(50), Duration::from_millis(100)]
        );
    }

    #[tokio::test]
    async fn stops_immediately_on_non_retryable_error() {
        let policy = ReconnectPolicy::default();
        let calls = Arc::new(Mutex::new(0usize));
        let sleeps = Arc::new(Mutex::new(Vec::<Duration>::new()));

        let res: Result<(), ConnectError> = reconnect_with_sleeper(
            &policy,
            ConnectError::is_retryable,
            {
                let sleeps = Arc::clone(&sleeps);
                move |d| {
                    sleeps.lock().unwrap().push(d);
                    async {}
                }
            },
            {
                let calls = Arc::clone(&calls);
                move || {
                    *calls.lock().unwrap() += 1;
                    async {
                        Err(ConnectError::AuthFailed {
                            methods_tried: vec!["password"],
                        })
                    }
                }
            },
        )
        .await;

        assert!(matches!(res, Err(ConnectError::AuthFailed { .. })));
        assert_eq!(*calls.lock().unwrap(), 1);
        assert!(sleeps.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn returns_last_error_when_attempts_exhausted() {
        let policy = ReconnectPolicy {
            initial_delay: Duration::from_millis(10),
            max_delay: Duration::from_millis(100),
            multiplier: 2.0,
            max_attempts: Some(2),
        };
        let calls = Arc::new(Mutex::new(0usize));

        let res: Result<(), ConnectError> =
            reconnect_with_sleeper(&policy, ConnectError::is_retryable, |_| async {}, {
                let calls = Arc::clone(&calls);
                move || {
                    *calls.lock().unwrap() += 1;
                    async { Err(ConnectError::Timeout) }
                }
            })
            .await;

        assert!(matches!(res, Err(ConnectError::Timeout)));
        // 1 initial attempt + 2 retries = 3 calls
        assert_eq!(*calls.lock().unwrap(), 3);
    }
}
