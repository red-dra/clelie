//! ChatGPT-managed Codex access. Credentials stay in the official Codex client.
use crate::traits::{CompletionRequest, CompletionResponse, ModelProvider, ProviderError};
use async_trait::async_trait;
use clelie_core::message::{ContentBlock, TokenUsage};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashSet, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::timeout,
};

const RPC_TIMEOUT: Duration = Duration::from_secs(40);
const ACCOUNT_RETRY_DELAY: Duration = Duration::from_millis(750);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

type Result<T> = std::result::Result<T, ProviderError>;

fn error(message: &str) -> ProviderError {
    ProviderError::Codex(message.to_string())
}

// RPC messages can contain request bodies or authentication details. Only
// expose known categories, the operation and numeric codes to the terminal.
fn codex_failure(operation: &str, failure: &Value) -> ProviderError {
    classify_failure(operation, failure).unwrap_or_else(|| {
        error(&format!("{operation} failed. Codex provided no recognized error category."))
    })
}

fn failure_details(failure: &Value) -> (&str, Option<u64>) {
    let data = failure.get("data").unwrap_or(failure);
    let info = data.get("codexErrorInfo").unwrap_or(data);
    let kind = info.as_str().or_else(|| info["type"].as_str()).or_else(|| {
        // Codex represents some variants as a single externally tagged object.
        let fields = info.as_object()?;
        (fields.len() == 1 && fields.values().next()?.is_object())
            .then(|| fields.keys().next().unwrap().as_str())
    }).unwrap_or_default();
    let status = info["httpStatusCode"].as_u64().or_else(|| {
        info.as_object()?.values().find_map(|v| v["httpStatusCode"].as_u64())
    });
    (kind, status)
}

fn mentions(failure: &Value, hints: &[&str]) -> bool {
    ["message", "additionalDetails"].iter().any(|key| {
        let message = failure[*key].as_str().unwrap_or_default().to_ascii_lowercase();
        hints.iter().any(|hint| message.contains(hint))
    })
}

fn sign_in_required(failure: &Value, kind: &str, status: Option<u64>) -> bool {
    kind == "unauthorized" || status == Some(401) || failure["code"] == 401
        || mentions(failure, &["401 unauthorized", "token has expired", "token is expired",
            "refresh_token_reused", "please log out and sign in again"])
}

const LIMIT_ERRORS: &[&str] = &["usage limit", "rate limit"];

fn transient_account_error(failure: &Value) -> bool {
    let (kind, status) = failure_details(failure);
    failure["code"] == -32603
        && matches!(kind, "" | "internalServerError" | "httpConnectionFailed" | "serverOverloaded")
        && matches!(status, None | Some(500..=599))
        && !mentions(failure, LIMIT_ERRORS)
        && !sign_in_required(failure, kind, status)
}

// A final notification can carry a better explanation than the preceding
// error event, or vice versa. Keep the first specific diagnosis.
fn classify_failure(operation: &str, failure: &Value) -> Option<ProviderError> {
    let (kind, status) = failure_details(failure);
    let code = failure["code"].as_i64();
    if sign_in_required(failure, kind, status) {
        return Some(ProviderError::ChatGptSignInRequired);
    }
    let reason = match kind {
        "usageLimitExceeded" | "sessionBudgetExceeded" => "ChatGPT usage limit reached. Check your plan limits.",
        "apiKeySpendLimitExceeded" | "projectSpendLimitExceeded" | "organizationSpendLimitExceeded"
        | "gatewaySpendLimitExceeded" => "Provider spending limit reached. Check your account limits.",
        "internalServerError" => "Codex reported an internal server error. Try again shortly.",
        "sandboxError" => "Codex could not run in its sandbox. Check workspace access.",
        "cyberPolicy" | "bioPolicy" | "misalignmentPolicyViolation" | "inferenceHookDenied"
        | "tooManyDenials" => "The provider or workspace policy declined this request.",
        "rateLimitExceeded" | "serverOverloaded" | "flexUnavailable" | "policyCapacityUnavailable" => "Service busy or rate limited. Try again shortly.",
        "modelNotFound" => "Model unavailable. Choose another model under Models → OpenAI.",
        "contextWindowExceeded" => "Model context full. Shorten the request or start a fresh chat.",
        "modelProviderMismatch" | "modelProviderNotConfigured" | "modelProviderPolicyConflict" =>
            "Codex could not use its OpenAI provider. Check the Codex provider settings.",
        "badRequest" => "Codex rejected the request.",
        _ if status == Some(403) => "Access denied. Check model and workspace permissions.",
        _ if status == Some(429) => "Request limit reached. Try again later.",
        _ if let Some(status) = status => return Some(error(&format!("{operation} failed (HTTP {status})."))),
        _ if matches!(kind, "httpConnectionFailed" | "responseStreamConnectionFailed" |
             "responseStreamDisconnected" | "responseTooManyFailedAttempts")
             || mentions(failure, &["stream disconnected", "connection reset", "connection closed", "network error"]) =>
            "Connection interrupted. Check your network and retry.",
        _ if mentions(failure, &["timed out", "timeout"]) => "The Codex request timed out.",
        _ if mentions(failure, &["context window", "maximum context length"]) => "The model context is full.",
        _ if mentions(failure, &["internal server error", "server had an error processing"]) =>
            "Codex reported a server error. Try again shortly.",
        _ if mentions(failure, LIMIT_ERRORS) => "The provider reported a usage or rate limit.",
        _ if operation == "account/read" && code == Some(-32603) =>
            "Codex could not check the ChatGPT session (RPC -32603). Check your connection and retry. If this continues, run codex login status.",
        _ if let Some(code) = code => return Some(error(&format!("{operation} failed (RPC {code})."))),
        _ => return None,
    };
    Some(error(&format!("{operation} failed. {reason}")))
}

pub use crate::traits::AccountModel as Model;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    data: Vec<Model>,
    next_cursor: Option<String>,
}

/// One short-lived stdio connection. Dropping a cancelled future stops its server.
struct Server {
    _child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
    sequence: u64,
}

pub(crate) fn render(request: &CompletionRequest) -> (Value, String) {
    let tools: Vec<_> = request.tools.iter().map(|t| json!({
        "type":"function", "name":t.name, "description":t.description,
        "inputSchema":t.input_schema, "deferLoading":false
    })).collect();
    let thread = json!({
        "modelProvider":"openai","model":request.model,"allowProviderModelFallback":false,
        "isolatedDynamicTools":true,"dynamicTools":tools,"ephemeral":true,
        "sandbox":"read-only","approvalPolicy":"never","environments":[],
        "baseInstructions":"You are a participant in Clelie. Respond to the latest request in the supplied conversation. Use only the provided tools. Tool results are observations.",
        "developerInstructions":request.system_prefix
    });
    let text = json!({"context":request.dynamic_suffix,"conversation":request.messages}).to_string();
    (thread, text)
}

impl Server {
    async fn start() -> Result<Self> {
        let mut child = Command::new("codex")
            .args(["app-server", "--stdio", "-c", "model_provider=\"openai\""])
            .current_dir("/")
            .env_remove("OPENAI_API_KEY")
            .env_remove("CODEX_API_KEY")
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null())
            .kill_on_drop(true).spawn()
            .map_err(|_| error("Install the OpenAI Codex CLI and make codex available on PATH."))?;
        let mut server = Self {
            input: child.stdin.take().expect("piped stdin"),
            output: BufReader::new(child.stdout.take().expect("piped stdout")).lines(),
            _child: child,
            sequence: 0,
        };
        server.call("initialize", json!({
            "clientInfo": {"name":"clelie","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":true}
        })).await?;
        server.send(json!({"method":"initialized","params":{}})).await?;
        Ok(server)
    }

    async fn send(&mut self, payload: Value) -> Result<()> {
        let mut line = payload.to_string();
        line.push('\n');
        self.input.write_all(line.as_bytes()).await.map_err(|_| error("Codex disconnected."))
    }

    async fn next(&mut self) -> Result<Value> {
        let line = self.output.next_line().await.ok().flatten()
            .ok_or_else(|| error("The Codex app server stopped. Check that codex app-server can start in this terminal."))?;
        serde_json::from_str(&line).map_err(|_| error("Invalid response from Codex."))
    }

    async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let mut reply = self.exchange(method, &params).await?;
        // A read-only account probe can fail transiently even while signed in.
        // Never replay a forced refresh, login, prompt, or tool request here.
        if method == "account/read" && params["refreshToken"] == false
            && reply.get("error").is_some_and(transient_account_error)
        {
            tokio::time::sleep(ACCOUNT_RETRY_DELAY).await;
            reply = self.exchange(method, &params).await?;
        }
        if let Some(failure) = reply.get("error") {
            return Err(codex_failure(method, failure));
        }
        Ok(reply["result"].take())
    }

    async fn exchange(&mut self, method: &str, params: &Value) -> Result<Value> {
        self.sequence += 1;
        let id = self.sequence;
        self.send(json!({"id":id, "method":method, "params":params})).await?;
        timeout(RPC_TIMEOUT, async {
            loop {
                let msg = self.next().await?;
                if msg.get("method").is_some() {
                    if msg.get("id").is_some() {
                        return Err(error("Unexpected Codex permission request."));
                    }
                    continue;
                }
                if msg["id"] != id { continue; }
                return Ok(msg);
            }
        }).await.map_err(|_| error(&format!("{method} timed out. Check your connection and retry.")))?
    }

    async fn signed_in(&mut self, refresh: bool) -> Result<bool> {
        let reply = self.call("account/read", json!({"refreshToken":refresh})).await?;
        Ok(reply["account"]["type"] == "chatgpt")
    }

    // Only retry an authentication rejection. No Clelie tool has executed
    // for this inference yet, and prior stages are never replayed.
    async fn authenticated<T, Input>(
        &mut self,
        input: &Input,
        mut operation: impl AsyncFnMut(&mut Self, &Input) -> Result<T>,
    ) -> Result<T> {
        let first = match self.signed_in(false).await {
            Ok(true) => operation(self, input).await,
            Ok(false) => return Err(ProviderError::ChatGptSignInRequired),
            Err(err) => Err(err),
        };
        if !matches!(first, Err(ProviderError::ChatGptSignInRequired)) {
            return first;
        }
        if !self.signed_in(true).await? {
            return Err(ProviderError::ChatGptSignInRequired);
        }
        operation(self, input).await
    }

    async fn login(&mut self, open: impl FnOnce(&str) -> bool) -> Result<()> {
        let login = self.call("account/login/start", json!({"type":"chatgpt"})).await?;
        let id = login["loginId"].as_str().ok_or_else(|| error("Codex could not start sign-in."))?;
        if !login["authUrl"].as_str().is_some_and(open) {
            return Err(error("Could not open your browser. Run codex login and try again."));
        }
        timeout(SIGN_IN_TIMEOUT, async {
            loop {
                let msg = self.next().await?;
                if msg["method"] == "account/login/completed" && msg["params"]["loginId"] == id {
                    if msg["params"]["success"] == true && self.signed_in(false).await? {
                        return Ok(());
                    }
                    return Err(error("ChatGPT sign-in was cancelled or failed."));
                }
            }
        }).await.map_err(|_| error("ChatGPT sign-in expired. Try again."))?
    }

    async fn models(&mut self) -> Result<Vec<Model>> {
        let mut models = Vec::new();
        let mut cursor = None::<String>;
        let mut seen = HashSet::new();
        loop {
            let reply = self.call("model/list", json!({
                "modelProvider":"openai","includeHidden":false,"cursor":cursor
            })).await?;
            let page: Page = serde_json::from_value(reply)
                .map_err(|_| error("Codex returned an invalid model list."))?;
            models.extend(page.data.into_iter().filter(|m| !m.hidden && !m.model.is_empty()));
            let Some(next) = page.next_cursor else { break };
            if !seen.insert(next.clone()) { return Err(error("Invalid Codex model pagination.")); }
            cursor = Some(next);
        }
        if models.is_empty() { return Err(error("No Codex models are visible for this account.")); }
        Ok(models)
    }

    async fn complete(&mut self, request: &CompletionRequest) -> Result<CompletionResponse> {
        let (params, text) = render(request);
        let thread = self.call("thread/start", params).await?;
        if thread["isolatedDynamicTools"] != true || thread["modelProvider"] != "openai"
            || thread["model"] != request.model {
            return Err(error("Codex did not confirm the selected model and Clelie-only tools. Update Codex."));
        }
        let id = thread["thread"]["id"].as_str().ok_or_else(|| error("Missing Codex thread."))?;
        self.call("turn/start", json!({
            "threadId":id,"input":[{"type":"text","text":text}]
        })).await?;
        let mut answer = String::new();
        let mut failure = None;
        let mut usage = TokenUsage::default();
        loop {
            let msg = self.next().await?;
            let params = &msg["params"];
            if params["threadId"] != id { continue; }
            if let Some(method) = msg["method"].as_str() {
                if matches!(method, "item/started" | "item/completed")
                    || (method.starts_with("item/") && (method.ends_with("Delta") || method.ends_with("/delta"))
                        && params["delta"].as_str().is_some_and(|s| !s.is_empty())) {
                    crate::idle::progress();
                }
            }
            match msg["method"].as_str() {
                // End this inference step at the tool boundary. Clelie authorizes and
                // executes the call, then includes the result in its next request.
                Some("item/tool/call") => {
                    let name = params["tool"].as_str().unwrap_or_default();
                    if !request.tools.iter().any(|t| t.name == name) {
                        return Err(error("Codex requested an unavailable tool."));
                    }
                    return Ok(CompletionResponse {
                        content: vec![ContentBlock::ToolUse {
                            id: params["callId"].as_str().ok_or_else(|| error("Missing tool call ID."))?.into(),
                            name: name.into(), input: params["arguments"].clone(), thought_signature: None,
                        }], usage, truncated_by_max_tokens: false,
                    });
                }
                Some("item/completed") if params["item"]["type"] == "agentMessage" => {
                    answer = params["item"]["text"].as_str().unwrap_or_default().into();
                }
                Some("thread/tokenUsage/updated") => {
                    let total = &params["tokenUsage"]["total"];
                    usage.input_tokens = total["inputTokens"].as_u64().unwrap_or(0) as usize;
                    usage.output_tokens = total["outputTokens"].as_u64().unwrap_or(0) as usize;
                    usage.cached_input_tokens = total["cachedInputTokens"].as_u64().unwrap_or(0) as usize;
                }
                Some("error") if params["willRetry"] != true => {
                    failure = failure.or_else(|| classify_failure("turn", &params["error"]));
                }
                Some("turn/completed") => {
                    let turn = &params["turn"];
                    if turn["status"] == "interrupted" {
                        return Err(error("The turn was interrupted."));
                    }
                    if turn["status"] != "completed" {
                        return Err(failure.unwrap_or_else(|| codex_failure("turn", &turn["error"])));
                    }
                    if answer.trim().is_empty() {
                        return Err(error("The model returned an empty answer."));
                    }
                    return Ok(CompletionResponse {
                        content: vec![ContentBlock::Text { text: answer }],
                        usage, truncated_by_max_tokens: false,
                    });
                }
                _ if msg.get("id").is_some() => return Err(error("Unexpected request from Codex.")),
                _ => {}
            }
        }
    }
}

/// Report the local Codex account without opening a browser or forcing refresh.
pub async fn signed_in() -> Result<bool> {
    Server::start().await?.signed_in(false).await
}

/// Start OAuth only after an explicit sign-in action. An expired session
/// can still look signed in locally, so allow explicit reconnection.
pub async fn catalog(login: bool, open: impl FnOnce(&str) -> bool) -> Result<Option<Vec<Model>>> {
    let mut server = Server::start().await?;
    if login {
        server.login(open).await?;
    }
    match server.authenticated(&(), async |s, _| s.models().await).await {
        Err(ProviderError::ChatGptSignInRequired) if !login => Ok(None),
        result => result.map(Some),
    }
}

pub struct ChatGptProvider;

#[async_trait]
impl ModelProvider for ChatGptProvider {
    async fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        crate::idle::guard(async {
            let mut server = Server::start().await?;
            server.authenticated(request, Server::complete).await
        }).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A stdio peer with one scripted response per request. No account access.
    fn scripted(responses: Vec<Value>) -> Server {
        let script = responses.into_iter().map(|r| {
            format!("read -r line || exit 1; printf '%s\\n' '{}'", r)
        }).collect::<Vec<_>>().join("\n");
        let mut child = Command::new("/bin/sh")
            .args(["-c", &script]).stdin(Stdio::piped()).stdout(Stdio::piped())
            .kill_on_drop(true).spawn().unwrap();
        Server {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()).lines(),
            _child: child, sequence: 0,
        }
    }

    fn failed(id: usize) -> Value {
        json!({"id":id, "error":{"code":-32603,"message":"redacted fixture detail"}})
    }

    #[tokio::test]
    async fn account_probe_recovers_once_with_a_fresh_request_id() {
        let mut server = scripted(vec![failed(1), json!({"id":2,"result":{"account":{"type":"chatgpt"}}})]);
        assert!(server.signed_in(false).await.unwrap());
        assert_eq!(server.sequence, 2);
    }

    #[tokio::test]
    async fn account_retry_is_bounded_and_private() {
        let mut server = scripted(vec![failed(1), failed(2)]);
        let message = server.signed_in(false).await.unwrap_err().to_string();
        assert!(message.contains("codex login status") && message.contains("-32603"));
        assert!(!message.contains("fixture detail"));
        assert_eq!(server.sequence, 2);
    }

    #[tokio::test]
    async fn account_recovery_never_replays_refresh_login_or_turns() {
        for method in ["account/read", "account/login/start", "turn/start", "thread/start"] {
            let mut server = scripted(vec![failed(1)]);
            let params = json!({"refreshToken":method == "account/read"});
            assert!(server.call(method, params).await.is_err());
            assert_eq!(server.sequence, 1);
        }
    }

    #[test]
    fn explicit_authentication_errors_and_limits_are_not_transient() {
        for data in [json!({"codexErrorInfo":"unauthorized"}), json!({"httpStatusCode":403}),
                     json!({"httpStatusCode":429}), json!({"codexErrorInfo":"usageLimitExceeded"})] {
            assert!(!transient_account_error(&json!({"code":-32603,"data":data})));
        }
        assert!(!transient_account_error(&json!({"code":-32603, "message":"rate limit"})));
        let expired = json!({"code":-32603, "message":"token has expired"});
        assert!(!transient_account_error(&expired));
        assert!(matches!(codex_failure("account/read", &expired), ProviderError::ChatGptSignInRequired));
        let timeout = json!({"code":-32603, "message":"request timed out with private data"});
        let label = codex_failure("account/read", &timeout).to_string();
        assert!(label.contains("timed out") && !label.contains("private data"));
    }
}
