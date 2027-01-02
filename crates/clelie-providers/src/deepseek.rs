//! Recovery for an individual DeepSeek inference. Never restart the tool loop.
use crate::{
    discovery::is_deepseek_api,
    traits::{
        CompletionRequest, CompletionResponse, DeltaCallback, ModelProvider, ProviderError,
        StreamDelta,
    },
};
use clelie_core::card::{HarnessCard, ProviderKind};
use std::{
    fmt,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::time::{sleep, Instant};

pub fn applies(card: &HarnessCard) -> bool {
    matches!(card.provider, ProviderKind::OpenaiCompat)
        && card.base_url.as_deref().is_some_and(is_deepseek_api)
}

// This is the only DeepSeek failure text sent to a trace, teammate or UI.
// It can be constructed only here, from fixed categories and numeric fields.
#[derive(Debug)]
pub struct Failure(String);

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn transient(error: &ProviderError) -> bool {
    match error {
        ProviderError::Idle(_) | ProviderError::StreamInterrupted | ProviderError::Overloaded => {
            true
        }
        ProviderError::Http(e) => e.is_timeout() || e.is_connect() || e.is_body() || e.is_decode(),
        ProviderError::ApiError {
            status: 408 | 429 | 500..=599,
            ..
        } => true,
        _ => false,
    }
}

fn should_retry(error: &ProviderError, already_retried: bool, delivered: bool) -> bool {
    transient(error) && !already_retried && !delivered
}

pub async fn stream(
    provider: &dyn ModelProvider,
    request: &CompletionRequest,
    on_delta: DeltaCallback<'_>,
    on_retry: impl Fn(&str) + Send + Sync,
) -> Result<CompletionResponse, ProviderError> {
    let started = Instant::now();
    let mut first = None;
    loop {
        let delivered = AtomicBool::new(false);
        let forward = |delta: StreamDelta| {
            if matches!(&delta, StreamDelta::Thinking(s) | StreamDelta::Text(s) if !s.is_empty()) {
                delivered.store(true, Ordering::Relaxed);
            }
            on_delta(delta);
        };
        // A new watchdog per attempt. Keep-alive comments do not count as progress.
        let attempt = Instant::now();
        let error = match crate::idle::guard(provider.complete_stream(request, &forward)).await {
            Ok(output) => return Ok(output),
            Err(error) => error,
        };
        let public = error.public_reason();
        let reason = public.trim_end_matches('.');
        if should_retry(&error, first.is_some(), delivered.load(Ordering::Relaxed)) {
            let initial = format!("{reason} ({}s)", attempt.elapsed().as_secs());
            on_retry(&format!(
                "DeepSeek · {initial}. Retrying this request once."
            ));
            first = Some(initial);
            sleep(Duration::from_millis(750)).await;
            continue;
        }
        let elapsed = started.elapsed().as_secs();
        let report = match first {
            Some(initial) => format!("DeepSeek unavailable · {initial}. Retry failed · {reason} ({elapsed}s total, 2 attempts)."),
            None => format!("DeepSeek unavailable · {reason} ({elapsed}s, 1 attempt)."),
        };
        return Err(ProviderError::DeepSeek(Failure(report)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::{DeltaCallback, StreamDelta};
    use clelie_core::message::TokenUsage;
    use std::{future::pending, sync::atomic::AtomicUsize};

    struct Model(&'static str, AtomicUsize);
    impl Model {
        fn new(s: &'static str) -> Self {
            Self(s, AtomicUsize::new(0))
        }
        fn calls(&self) -> usize {
            self.1.load(Ordering::SeqCst)
        }
    }

    #[async_trait::async_trait]
    impl ModelProvider for Model {
        async fn complete(
            &self,
            _: &CompletionRequest,
        ) -> Result<CompletionResponse, ProviderError> {
            unreachable!()
        }
        async fn complete_stream(
            &self,
            _: &CompletionRequest,
            delta: DeltaCallback<'_>,
        ) -> Result<CompletionResponse, ProviderError> {
            let n = self.1.fetch_add(1, Ordering::SeqCst);
            if self.0 == "recover" && n == 1 {
                return Ok(CompletionResponse {
                    content: vec![],
                    usage: TokenUsage::default(),
                    truncated_by_max_tokens: false,
                });
            }
            match self.0 {
                "stall" => pending().await,
                "recover" => Err(ProviderError::StreamInterrupted),
                "partial" => {
                    delta(StreamDelta::Text("already visible".into()));
                    Err(ProviderError::StreamInterrupted)
                }
                "cooldown" => Err(ProviderError::Backoff { status: 503 }),
                "parse" => Err(ProviderError::Parse("PRIVATE".into())),
                status => Err(ProviderError::ApiError {
                    status: status.parse().unwrap(),
                    body: "PRIVATE https://sensitive.invalid".into(),
                }),
            }
        }
    }

    fn request() -> CompletionRequest {
        CompletionRequest {
            model: "deepseek-flash".into(),
            messages: vec![],
            tools: vec![],
            max_tokens: 64,
            system_prefix: String::new(),
            dynamic_suffix: String::new(),
        }
    }

    #[test]
    fn lean_agreement_retry() {
        let cases = include_str!("../../../verification/decisions.txt")
            .lines()
            .find_map(|line| line.strip_prefix("retry "))
            .unwrap();
        assert_eq!(cases.len(), 8);
        for (mask, expected) in cases.bytes().enumerate() {
            let error = if mask & 1 != 0 {
                ProviderError::StreamInterrupted
            } else {
                ProviderError::StreamRejected
            };
            assert_eq!(
                should_retry(&error, mask & 2 != 0, mask & 4 != 0),
                expected == b'1',
                "retry case {mask}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn separate_deadlines_short_backoff_and_redacted_final_reason() {
        for (case, attempts, expected) in [
            ("stall", 2, "timed out"),
            ("524", 2, "HTTP 524"),
            ("503", 2, "HTTP 503"),
            ("429", 2, "HTTP 429"),
            ("401", 1, "HTTP 401"),
            ("402", 1, "HTTP 402"),
            ("400", 1, "HTTP 400"),
            ("parse", 1, "Invalid provider response"),
            ("cooldown", 1, "later retry"),
            ("partial", 1, "interrupted"),
        ] {
            let model = Model::new(case);
            let start = Instant::now();
            let error = stream(&model, &request(), &|_| {}, |_| {})
                .await
                .unwrap_err()
                .to_string();
            assert_eq!(model.calls(), attempts, "{case}");
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("PRIVATE") && !error.contains("https"));
            let wait = if case == "stall" {
                crate::idle::limit() * 2
            } else {
                Duration::ZERO
            };
            assert_eq!(
                start.elapsed(),
                wait + Duration::from_millis(750 * (attempts as u64 - 1))
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn recovery_and_cancellation_never_start_a_third_attempt() {
        let model = Model::new("recover");
        stream(&model, &request(), &|_| {}, |notice| {
            assert!(notice.contains("interrupted"));
        })
        .await
        .unwrap();
        assert_eq!(model.calls(), 2);
        let stalled = Model::new("503");
        let cancelled = tokio::time::timeout(
            Duration::from_millis(100),
            stream(&stalled, &request(), &|_| {}, |_| {}),
        )
        .await;
        assert!(cancelled.is_err());
        sleep(Duration::from_secs(1)).await;
        assert_eq!(stalled.calls(), 1);
    }
}
