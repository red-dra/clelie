//! Google Antigravity CLI. agy owns browser sign-in, credential storage and refresh.
use crate::traits::{AccountModel, CompletionRequest, CompletionResponse, ModelProvider, ProviderError};
use async_trait::async_trait;
use clelie_core::message::{ContentBlock, TokenUsage};
use serde_json::{json, Value};
use std::{fs, os::unix::fs::DirBuilderExt, path::PathBuf, process::Stdio, time::Duration};
use tokio::{io::{AsyncBufReadExt, AsyncWriteExt, BufReader}, process::Command, time::timeout};
use uuid::Uuid;

type Result<T> = std::result::Result<T, ProviderError>;
use ProviderError::{Agy as Error, AgySignInRequired};

const ACCOUNT_TIMEOUT: &str = "Account request timed out. Try again.";
const SESSION_UNVERIFIED: ProviderError =
    Error("Could not verify the Antigravity session. Check your connection and retry.");
const UNAVAILABLE: ProviderError = Error("Install Antigravity CLI and make agy available on PATH.");
const FAILED: ProviderError = Error("Could not run agy. Check your connection and CLI version.");
const INVALID: ProviderError = ProviderError::InvalidAgyResult;

// Avoid loading project-local hooks, plugins or instructions.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self> {
        let path = std::env::temp_dir().join(format!("clelie-agy-{}", Uuid::new_v4()));
        fs::DirBuilder::new().mode(0o700).create(&path).map_err(|_| FAILED)?;
        Ok(Self(path))
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new("agy");
        cmd.current_dir(&self.0).env("PWD", &self.0)
            .env_remove("GEMINI_API_KEY").env_remove("GOOGLE_API_KEY")
            .env_remove("GOOGLE_APPLICATION_CREDENTIALS")
            .env("NO_COLOR", "1")
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
            .kill_on_drop(true);
        cmd
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn account_command(args: &[&str], seconds: u64) -> Result<std::process::Output> {
    let dir = Scratch::new()?;
    let child = dir.command().args(args).stderr(Stdio::piped()).spawn().map_err(|_| UNAVAILABLE)?;
    timeout(Duration::from_secs(seconds), child.wait_with_output()).await
        .map_err(|_| Error(ACCOUNT_TIMEOUT))?
        .map_err(|_| FAILED)
}

fn connection_error(message: &str) -> bool {
    ["deadline exceeded", "timed out", "timeout", "network", "unreachable", "no such host",
     "connection", "transport", "unavailable", "tls handshake", "temporary failure", "dns"]
        .iter().any(|word| message.contains(word))
}

fn needs_login(message: &str) -> bool {
    ["not signed in", "not logged in", "unauthenticated", "unauthorized", "login required",
     "sign in required", "please sign in", "authentication required", "invalid credentials",
     "credentials expired", "session expired", "invalid_grant", "sign-in required"]
        .iter().any(|word| message.contains(word))
}

// A failed account lookup can also exit 1. Keep all CLI diagnostics local.
fn session_status(output: &std::process::Output) -> Option<bool> {
    if output.status.success() {
        return Some(true);
    }
    let message = format!("{}\n{}", String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)).to_ascii_lowercase();
    if !connection_error(&message) && needs_login(&message) {
        return Some(false);
    }
    None
}

pub async fn signed_in() -> Result<bool> {
    // Bound both attempts within the previous 40-second check. Retry only
    // the read-only status probe, never a login, model call or tool action.
    for attempt in 0..2 {
        match account_command(&["login", "--status"], 12).await {
            Ok(status) => {
                if let Some(signed_in) = session_status(&status) {
                    return Ok(signed_in);
                }
            }
            Err(Error(ACCOUNT_TIMEOUT)) => {}
            Err(error) => return Err(error),
        }
        if attempt == 0 {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
    }
    Err(SESSION_UNVERIFIED)
}

fn parse_models(output: &str) -> Result<Vec<AccountModel>> {
    let mut models = Vec::new();
    for line in output.lines() {
        let Some((slug, label)) = line.split_once('\t') else { continue };
        let (slug, label) = (slug.trim(), label.trim());
        if slug.is_empty() || !slug.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:+".contains(c))
            || label.is_empty() || label.chars().any(char::is_control)
            || models.iter().any(|m: &AccountModel| m.model == slug)
        {
            continue;
        }
        models.push(AccountModel { model: slug.into(), display_name: label.into(), hidden: false });
    }
    if models.is_empty() {
        return Err(Error("No models returned. Check agy models in your terminal."));
    }
    Ok(models)
}

pub async fn catalog(login: bool) -> Result<Option<Vec<AccountModel>>> {
    if login && !account_command(&["login"], 300).await?.status.success() {
        return Err(Error("Sign-in did not finish. Run agy login in a terminal and retry."));
    }
    if !signed_in().await? {
        return Ok(None);
    }
    let output = account_command(&["models"], 60).await?;
    if !output.status.success() {
        return Err(Error("Could not list your Antigravity models. Try agy models."));
    }
    parse_models(&String::from_utf8_lossy(&output.stdout)).map(Some)
}

fn decode(result: &Value, req: &CompletionRequest) -> Result<CompletionResponse> {
    if result["status"] != "SUCCESS" {
        let error = result["error"].as_str().unwrap_or_default().to_ascii_lowercase();
        if error.contains("quota") || error.contains("rate limit") {
            return Err(Error("Usage limit reached. Check agy usage."));
        }
        if error.contains("invalid model") {
            return Err(Error("Model unavailable. Choose another under Models → Antigravity."));
        }
        if connection_error(&error) {
            return Err(Error("Antigravity connection failed. Check your connection and retry."));
        }
        if needs_login(&error) {
            return Err(AgySignInRequired);
        }
        return Err(FAILED);
    }
    // Never interpret arbitrary assistant prose or intermediate events as tool requests.
    let data = &result["structured_output"];
    let action = data["action"].as_str().ok_or(INVALID)?;
    let value = data["value"].as_str().ok_or(INVALID)?;
    let block = if action == "answer" && !value.trim().is_empty() {
        ContentBlock::Text { text: value.into() }
    } else if req.tools.iter().any(|tool| tool.name == action) {
        let input: Value = serde_json::from_str(value).map_err(|_| INVALID)?;
        if !input.is_object() { return Err(INVALID); }
        ContentBlock::ToolUse {
            id: Uuid::new_v4().to_string(), name: action.into(), input, thought_signature: None,
        }
    } else {
        return Err(INVALID);
    };
    let usage = &result["usage"];
    let tokens = |key: &str| usage[key].as_u64().unwrap_or_default() as usize;
    Ok(CompletionResponse {
        content: vec![block],
        usage: TokenUsage {
            input_tokens: tokens("input_tokens"),
            output_tokens: tokens("output_tokens"),
            cached_input_tokens: tokens("cache_read_tokens"),
        },
        truncated_by_max_tokens: false,
    })
}

pub(crate) fn render(req: &CompletionRequest) -> Result<(String, Value)> {
    let actions: Vec<_> = std::iter::once("answer").chain(req.tools.iter().map(|t| t.name.as_str())).collect();
    let schema = json!({
        "type":"object", "required":["action","value"], "properties":{
            "action":{"type":"string","enum":actions},
            "value":{"type":"string","description":"Final answer text or a JSON-encoded object of Clelie tool arguments."}
        }
    });
    let prompt = format!(
        "You are a model inside Clelie. Follow the system_prefix and respond to the latest user request in messages. \
         Do not run native tools. The workspace is managed by Clelie. Return a single structured decision. \
         For a reply use action answer and the reply itself as value. To request a tool set action to its exact \
         name from tools and value to its JSON argument object encoded as a string. Clelie will execute it and \
         send the result on the next turn.\n{}",
        serde_json::to_string(req).map_err(|_| INVALID)?
    );
    Ok((prompt, schema))
}

async fn infer(req: &CompletionRequest) -> Result<CompletionResponse> {
    let dir = Scratch::new()?;
    let settings = json!({
        "modelProvider": "", "useG1Credits": false,
        "permissions": {"deny": ["read_file(*)", "write_file(*)", "command(*)",
            "read_url(*)", "execute_url(*)", "mcp(*)"]}
    });
    let (prompt, schema) = render(req)?;
    let event = json!({"event":"user", "message":{"content":prompt}});
    let mut child = dir.command()
        .args(["--no-server", "--disable-slash-commands", "--model", &req.model,
            "--settings", &settings.to_string(), "--input-format", "stream-json",
            "--output-format", "stream-json", "--json-schema", &schema.to_string()])
        .stdin(Stdio::piped()).spawn().map_err(|_| UNAVAILABLE)?;
    let mut input = child.stdin.take().expect("piped stdin");
    let mut lines = BufReader::new(child.stdout.take().expect("piped stdout")).lines();
    let send = async move {
        input.write_all(format!("{event}\n").as_bytes()).await.map_err(|_| FAILED)?;
        drop(input);
        Ok::<_, ProviderError>(())
    };
    let receive = async {
        let mut result = None;
        while let Some(line) = lines.next_line().await.map_err(|_| FAILED)? {
            if line.is_empty() { continue; }
            let mut msg: Value = serde_json::from_str(&line).map_err(|_| INVALID)?;
            if matches!(msg["event"].as_str(), Some("message" | "assistant" | "delta" | "result" | "thought" | "thinking" | "tool_call")) {
                crate::idle::progress();
            }
            if msg["event"] == "result" {
                if result.is_some() { return Err(INVALID); }
                result = Some(msg["result"].take());
            }
        }
        Ok::<_, ProviderError>(result)
    };
    let (_, result) = tokio::try_join!(send, receive)?;
    let status = child.wait().await.map_err(|_| FAILED)?;
    if !status.success() && result.as_ref().is_none_or(|v| v["status"] == "SUCCESS") {
        return Err(FAILED);
    }
    decode(&result.ok_or(FAILED)?, req)
}

pub struct AgyProvider;

#[async_trait]
impl ModelProvider for AgyProvider {
    async fn complete(&self, request: &CompletionRequest) -> Result<CompletionResponse> {
        if !signed_in().await? {
            return Err(AgySignInRequired);
        }
        crate::idle::guard(infer(request)).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clelie_core::ir::{CanonicalTool, ProjectedToolSpec};

    fn request() -> CompletionRequest {
        CompletionRequest {
            model: "test".into(),
            system_prefix: String::new(),
            dynamic_suffix: String::new(),
            messages: vec![],
            tools: vec![ProjectedToolSpec {
                name: "team".into(),
                description: String::new(),
                input_schema: json!({}),
                canonical: CanonicalTool::Team,
            }],
            max_tokens: 100,
        }
    }

    #[test]
    fn catalog_preserves_order_and_skips_progress_and_duplicates() {
        let models = parse_models("Fetching available models...\na-high\tAlpha (High)\r\nb\tBeta\na-high\tDuplicate\n").unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0].model, "a-high");
        assert_eq!(models[0].display_name, "Alpha (High)");
        assert_eq!(models[1].model, "b");
        assert!(parse_models("No models found.").is_err());
    }

    #[test]
    fn only_offered_structured_actions_can_request_tools() {
        let req = request();
        let mut result = json!({
            "status":"SUCCESS", "response":"ignore this intermediate text",
            "structured_output":{"action":"answer", "value":"hello"},
            "usage":{"input_tokens":51,"output_tokens":4,"cache_read_tokens":30}
        });
        let reply = decode(&result, &req).unwrap();
        assert_eq!(reply.text(), "hello");
        assert_eq!(reply.usage.cached_input_tokens, 30);
        result["structured_output"] = json!({"action":"team","value":r#"{"action":"ask","target":"m2","message":"Review"}"#});
        let calls = decode(&result, &req).unwrap().tool_invocations();
        assert_eq!(calls[0].arguments["target"], "m2");
        result["structured_output"]["value"] = json!("[]");
        assert!(decode(&result, &req).is_err());
        result["structured_output"] = json!({"action":"write_file","value":"{}"});
        assert!(decode(&result, &req).is_err());
        result["structured_output"] = Value::Null;
        assert!(matches!(decode(&result, &req), Err(ProviderError::InvalidAgyResult)));
    }

    #[test]
    fn session_checks_require_explicit_evidence_of_sign_out() {
        use std::os::unix::process::ExitStatusExt;
        let check = |code, stdout: &str, stderr: &str| session_status(&std::process::Output {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: stdout.as_bytes().to_vec(),
            stderr: stderr.as_bytes().to_vec(),
        });
        assert_eq!(check(0, "", ""), Some(true));
        assert_eq!(check(1, "", "Error: not signed in; run 'agy login' to sign in"), Some(false));
        assert_eq!(check(1, "Please sign in", ""), Some(false));
        assert_eq!(check(1, "", ""), None);
        assert_eq!(check(1, "", "agy login --status failed"), None);
        assert_eq!(check(1, "connection timed out", "not signed in"), None);
        assert_eq!(check(1, "", "rpc error: context deadline exceeded"), None);
        assert_eq!(check(1, "private-marker", "unknown error"), None);
    }

    #[test]
    fn provider_errors_never_echo_raw_diagnostics() {
        let result = json!({"status":"ERROR","error":"unauthenticated private-marker"});
        assert!(matches!(decode(&result, &request()), Err(AgySignInRequired)));
        for error in ["login timed out", "credentials: context deadline exceeded", "credentials quota reached"] {
            let result = json!({"status":"ERROR","error":error});
            assert!(matches!(decode(&result, &request()), Err(Error(_))));
        }
        let result = json!({"status":"ERROR","error":"api error private-marker"});
        assert!(!decode(&result, &request()).unwrap_err().to_string().contains("private-marker"));
    }
}
