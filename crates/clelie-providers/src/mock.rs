use crate::traits::{CompletionRequest, CompletionResponse, ModelProvider, ProviderError};
use async_trait::async_trait;
use std::collections::VecDeque;
use std::sync::Mutex;

type ScriptedResponder = Box<dyn Fn(&CompletionRequest) -> CompletionResponse + Send + Sync>;

/// Deterministic mock provider for offline testing of polymorphic grammar morphing,
/// sensor-driven open-goal loops, and multi-model escalation.
pub struct MockProvider {
    script: Mutex<VecDeque<ScriptedResponder>>,
}

impl MockProvider {
    pub fn from_responses(responses: Vec<CompletionResponse>) -> Self {
        let queue = responses
            .into_iter()
            .map(|resp| -> ScriptedResponder { Box::new(move |_| resp.clone()) })
            .collect();
        Self {
            script: Mutex::new(queue),
        }
    }

    pub fn from_handlers(handlers: Vec<ScriptedResponder>) -> Self {
        Self {
            script: Mutex::new(handlers.into_iter().collect()),
        }
    }
}

#[async_trait]
impl ModelProvider for MockProvider {
    async fn complete(
        &self,
        request: &CompletionRequest,
    ) -> Result<CompletionResponse, ProviderError> {
        let handler = {
            let mut guard = self.script.lock().expect("mock lock");
            guard.pop_front()
        };
        match handler {
            Some(f) => Ok(f(request)),
            None => Err(ProviderError::Parse(
                "mock provider ran out of scripted turns".to_string(),
            )),
        }
    }
}
