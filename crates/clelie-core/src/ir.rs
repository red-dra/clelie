use crate::capability::Provenance;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Canonical, model-agnostic tool capabilities exposed upward by the OS kernel.
///
/// The polymorphic projector compiles these into model-specific tool schemas
/// (e.g., `hashline` vs `str_replace` vs `apply_patch` or CodeAct Python bindings).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CanonicalTool {
    ReadFile,
    WriteFile,
    EditFile,
    ListFiles,
    RunCommand,
    /// Isolated crew session tools. Never imply a host shell grant.
    WorkspaceCommand,
    /// Offline shell with read-only workspace access after external input.
    WorkspaceInspect,
    ReadTask,
    UpdateCharacter,
    WebSearch,
    WebFetch,
    EvalCode,
    /// Request-scoped collaboration, dispatched by the router only.
    Team,
    /// Dynamically discovered external MCP tool (`server::tool_name`).
    McpTool {
        server: String,
        name: String,
    },
}

impl CanonicalTool {
    pub fn workspace_command(taint: Option<&Provenance>) -> Self {
        if taint.is_some_and(Provenance::is_tainted) {
            Self::WorkspaceInspect
        } else {
            Self::WorkspaceCommand
        }
    }

    pub fn capability_id(&self) -> String {
        match self {
            CanonicalTool::Team => "team".to_string(),
            CanonicalTool::ReadFile => "fs:read".to_string(),
            CanonicalTool::WriteFile | CanonicalTool::EditFile => "fs:write".to_string(),
            CanonicalTool::ListFiles => "fs:list".to_string(),
            CanonicalTool::RunCommand => "exec:shell".to_string(),
            CanonicalTool::UpdateCharacter => "character:update".to_string(),
            CanonicalTool::ReadTask => "tasks:read".to_string(),
            CanonicalTool::WorkspaceInspect => "exec:inspect".to_string(),
            CanonicalTool::WorkspaceCommand => "exec:workspace".to_string(),
            CanonicalTool::WebSearch | CanonicalTool::WebFetch => "web:read".to_string(),
            CanonicalTool::EvalCode => "exec:sandbox_code".to_string(),
            CanonicalTool::McpTool { server, name } => format!("mcp:{server}:{name}"),
        }
    }

    pub fn is_side_effecting(&self) -> bool {
        matches!(
            self,
            CanonicalTool::UpdateCharacter
                | CanonicalTool::WriteFile
                | CanonicalTool::EditFile
                | CanonicalTool::RunCommand
                | CanonicalTool::WorkspaceCommand
                | CanonicalTool::EvalCode
                | CanonicalTool::McpTool { .. }
        )
    }
}

/// A projected tool specification ready to be sent to a model provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectedToolSpec {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub canonical: CanonicalTool,
}

/// A model-emitted tool invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolInvocation {
    pub call_id: String,
    pub tool_name: String,
    pub arguments: Value,
}

/// Result returned to the model after executing a projected tool call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionResult {
    pub call_id: String,
    pub tool_name: String,
    pub ok: bool,
    pub output: String,
    pub provenance: Provenance,
    /// True if the failure was specifically an edit-formatting/anchoring failure
    /// (signal used by the router to morph edit grammars mid-run).
    pub is_edit_format_failure: bool,
}

impl ToolExecutionResult {
    pub fn ok(inv: &ToolInvocation, output: impl Into<String>, provenance: Provenance) -> Self {
        Self {
            call_id: inv.call_id.clone(),
            tool_name: inv.tool_name.clone(),
            ok: true,
            output: output.into(),
            provenance,
            is_edit_format_failure: false,
        }
    }

    pub fn err(
        inv: &ToolInvocation,
        output: impl Into<String>,
        is_edit_format_failure: bool,
    ) -> Self {
        Self {
            call_id: inv.call_id.clone(),
            tool_name: inv.tool_name.clone(),
            ok: false,
            output: output.into(),
            provenance: Provenance::TrustedUser,
            is_edit_format_failure,
        }
    }
}
