//! Per-inference inactivity watchdog. Each contributor has its own clock.
//! Heartbeats and activity on other requests cannot keep a stalled turn alive.
use crate::traits::ProviderError;
use std::{cell::Cell, future::Future, time::Duration};
use tokio::time::{sleep_until, Instant};

tokio::task_local! {
    static LAST_PROGRESS: Cell<Instant>;
}

pub(crate) fn limit() -> Duration {
    let seconds = std::env::var("CLELIE_MODEL_IDLE_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|n| (1..=86400).contains(n))
        .unwrap_or(900);
    Duration::from_secs(seconds)
}

/// Called on actual provider output, even when a peer's deltas are hidden.
pub fn progress() {
    let _ = LAST_PROGRESS.try_with(|last| last.set(Instant::now()));
}

pub async fn guard<T>(
    work: impl Future<Output = Result<T, ProviderError>>,
) -> Result<T, ProviderError> {
    // Codex and agy may also be called directly outside the router.
    if LAST_PROGRESS.try_with(|_| ()).is_ok() {
        return work.await;
    }
    watch(limit(), work).await
}

async fn watch<T>(
    idle: Duration,
    work: impl Future<Output = Result<T, ProviderError>>,
) -> Result<T, ProviderError> {
    LAST_PROGRESS
        .scope(Cell::new(Instant::now()), async {
            tokio::pin!(work);
            loop {
                let deadline = LAST_PROGRESS.with(Cell::get) + idle;
                tokio::select! {
                    biased;
                    result = &mut work => return result,
                    _ = sleep_until(deadline) => {
                        if LAST_PROGRESS.with(Cell::get).elapsed() >= idle {
                            return Err(ProviderError::Idle(idle.as_secs()));
                        }
                    }
                }
            }
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::pending;
    use tokio::time::sleep;

    #[tokio::test(start_paused = true)]
    async fn active_turn_outlasts_silent_peer_and_resets_only_its_own_deadline() {
        let limit = Duration::from_secs(10);
        let start = Instant::now();
        let silent = tokio::spawn(async move {
            let stalled = watch(limit, pending::<Result<(), ProviderError>>()).await;
            assert!(matches!(stalled, Err(ProviderError::Idle(10))));
            assert_eq!(start.elapsed(), limit);
        });
        watch(limit, async {
            for _ in 0..6 {
                sleep(Duration::from_secs(6)).await;
                progress();
            }
            Ok(())
        })
        .await
        .unwrap();
        silent.await.unwrap();
        assert!(start.elapsed() > limit * 3);
    }
}
