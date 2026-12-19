use crate::hashline::{annotate, apply_hashline_replace};
use crate::str_replace::apply_str_replace;
use gracelyn_core::capability::Provenance;
use gracelyn_core::card::{ActionParadigm, EditGrammar};
use gracelyn_core::ir::{CanonicalTool, ProjectedToolSpec, ToolExecutionResult, ToolInvocation};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Compiles CanonicalTool IR into model-adapted tool surfaces and executes them
/// within a workspace root.
#[derive(Debug, Clone)]
pub struct ToolProjector {
    workspace_root: PathBuf,
    edit_grammar: EditGrammar,
    paradigm: ActionParadigm,
}

impl ToolProjector {
    pub fn new(
        workspace_root: impl Into<PathBuf>,
        edit_grammar: EditGrammar,
        paradigm: ActionParadigm,
    ) -> Self {
        Self {
            workspace_root: workspace_root.into(),
            edit_grammar,
            paradigm,
        }
    }

    pub fn edit_grammar(&self) -> EditGrammar {
        self.edit_grammar
    }

    pub fn set_edit_grammar(&mut self, grammar: EditGrammar) {
        self.edit_grammar = grammar;
    }

    pub fn paradigm(&self) -> ActionParadigm {
        self.paradigm
    }

    pub fn set_paradigm(&mut self, paradigm: ActionParadigm) {
        self.paradigm = paradigm;
    }

    /// Projects canonical capabilities into the active model's concrete tool definitions.
    pub fn project_tools(&self, canonicals: &[CanonicalTool]) -> Vec<ProjectedToolSpec> {
        let mut specs = Vec::new();

        for tool in canonicals {
            match tool {
                CanonicalTool::ReadFile => {
                    let desc = match self.edit_grammar {
                        EditGrammar::Hashline => {
                            "Read a workspace file. Lines are prefixed with immutable `<line>:<hash>| ` anchors for hash-verified edits."
                        }
                        _ => "Read a workspace file as UTF-8 text.",
                    };
                    specs.push(ProjectedToolSpec {
                        name: "read_file".to_string(),
                        description: desc.to_string(),
                        input_schema: json!({
                            "type": "object",
                            "properties": {
                                "path": { "type": "string", "description": "Workspace-relative file path" }
                            },
                            "required": ["path"]
                        }),
                        canonical: CanonicalTool::ReadFile,
                    });
                }
                CanonicalTool::EditFile => {
                    specs.push(self.project_edit_tool());
                }
                CanonicalTool::ListFiles => {
                    specs.push(ProjectedToolSpec {
                        name: "list_files".to_string(),
                        description: "List files in a workspace-relative directory.".to_string(),
                        input_schema: json!({
                            "type": "object",
                            "properties": {
                                "dir": { "type": "string", "description": "Relative directory (default '.')" }
                            }
                        }),
                        canonical: CanonicalTool::ListFiles,
                    });
                }
                CanonicalTool::RunCommand => {
                    specs.push(ProjectedToolSpec {
                        name: "run_command".to_string(),
                        description: "Run a deterministic shell command inside the workspace root."
                            .to_string(),
                        input_schema: json!({
                            "type": "object",
                            "properties": {
                                "command": { "type": "string", "description": "Command string to execute" }
                            },
                            "required": ["command"]
                        }),
                        canonical: CanonicalTool::RunCommand,
                    });
                }
                CanonicalTool::EvalCode => {
                    if self.paradigm == ActionParadigm::CodeAct {
                        specs.push(ProjectedToolSpec {
                            name: "eval_code".to_string(),
                            description: "Programmatic Tool Calling (CodeAct): execute a multi-step script and return only the filtered summary.".to_string(),
                            input_schema: json!({
                                "type": "object",
                                "properties": {
                                    "language": { "type": "string", "enum": ["python"] },
                                    "code": { "type": "string" }
                                },
                                "required": ["language", "code"]
                            }),
                            canonical: CanonicalTool::EvalCode,
                        });
                    }
                }
                CanonicalTool::McpTool { server, name } => {
                    specs.push(ProjectedToolSpec {
                        name: format!("mcp__{server}__{name}"),
                        description: format!("External MCP tool '{name}' from server '{server}'."),
                        input_schema: json!({ "type": "object" }),
                        canonical: tool.clone(),
                    });
                }
            }
        }

        specs
    }

    fn project_edit_tool(&self) -> ProjectedToolSpec {
        match self.edit_grammar {
            EditGrammar::Hashline => ProjectedToolSpec {
                name: "edit_file_hashline".to_string(),
                description: "Edit a file by referencing verified `<line>:<hash>` start and end anchors from `read_file`.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "start_anchor": { "type": "string", "description": "e.g. '12:a3'" },
                        "end_anchor": { "type": "string", "description": "e.g. '15:0f'" },
                        "replacement": { "type": "string" }
                    },
                    "required": ["path", "start_anchor", "end_anchor", "replacement"]
                }),
                canonical: CanonicalTool::EditFile,
            },
            EditGrammar::StrReplace => ProjectedToolSpec {
                name: "edit_file_str_replace".to_string(),
                description: "Edit a file by replacing one unique exact text match (`old_text` -> `new_text`).".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "old_text": { "type": "string" },
                        "new_text": { "type": "string" }
                    },
                    "required": ["path", "old_text", "new_text"]
                }),
                canonical: CanonicalTool::EditFile,
            },
            EditGrammar::ApplyPatch => ProjectedToolSpec {
                name: "edit_file_apply_patch".to_string(),
                description: "Edit a file by supplying exact old/new hunk blocks or full replacement content.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "old_text": { "type": "string" },
                        "new_text": { "type": "string" }
                    },
                    "required": ["path", "old_text", "new_text"]
                }),
                canonical: CanonicalTool::EditFile,
            },
        }
    }

    /// Maps a projected tool name back to its CanonicalTool capability for security checks.
    pub fn resolve_canonical(&self, tool_name: &str) -> Option<CanonicalTool> {
        match tool_name {
            "read_file" => Some(CanonicalTool::ReadFile),
            "edit_file_hashline" | "edit_file_str_replace" | "edit_file_apply_patch" => {
                Some(CanonicalTool::EditFile)
            }
            "list_files" => Some(CanonicalTool::ListFiles),
            "run_command" => Some(CanonicalTool::RunCommand),
            "eval_code" => Some(CanonicalTool::EvalCode),
            other if other.starts_with("mcp__") => {
                let rest = other.strip_prefix("mcp__")?;
                let (server, name) = rest.split_once("__")?;
                Some(CanonicalTool::McpTool {
                    server: server.to_string(),
                    name: name.to_string(),
                })
            }
            _ => None,
        }
    }

    /// Resolves a workspace-relative path safely (preventing path traversal outside root).
    fn safe_resolve(&self, rel: &str) -> Result<PathBuf, String> {
        let candidate = Path::new(rel);
        if candidate.is_absolute() {
            return Err("absolute paths are forbidden; use workspace-relative paths".to_string());
        }
        let joined = self.workspace_root.join(candidate);
        let canonical_root = self
            .workspace_root
            .canonicalize()
            .map_err(|e| format!("workspace root error: {e}"))?;
        let canonical_parent = joined
            .parent()
            .unwrap_or(&self.workspace_root)
            .canonicalize()
            .map_err(|e| format!("invalid path parent for '{rel}': {e}"))?;
        if !canonical_parent.starts_with(&canonical_root) {
            return Err(format!("path '{rel}' escapes workspace root"));
        }
        Ok(joined)
    }

    pub fn execute(&self, invocation: &ToolInvocation) -> ToolExecutionResult {
        match invocation.tool_name.as_str() {
            "read_file" => self.exec_read(invocation),
            "edit_file_hashline" => self.exec_edit_hashline(invocation),
            "edit_file_str_replace" | "edit_file_apply_patch" => {
                self.exec_edit_str_replace(invocation)
            }
            "list_files" => self.exec_list(invocation),
            "run_command" => self.exec_command(invocation),
            _ => ToolExecutionResult {
                call_id: invocation.call_id.clone(),
                tool_name: invocation.tool_name.clone(),
                ok: false,
                output: format!("unknown projected tool '{}'", invocation.tool_name),
                provenance: Provenance::TrustedUser,
                is_edit_format_failure: false,
            },
        }
    }

    fn exec_read(&self, inv: &ToolInvocation) -> ToolExecutionResult {
        let rel = inv
            .arguments
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        match self.safe_resolve(rel).and_then(|p| {
            fs::read_to_string(&p).map_err(|e| format!("failed to read '{rel}': {e}"))
        }) {
            Ok(content) => {
                let output = match self.edit_grammar {
                    EditGrammar::Hashline => annotate(&content),
                    _ => content,
                };
                ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: true,
                    output,
                    provenance: Provenance::WorkspaceFile {
                        path: rel.to_string(),
                    },
                    is_edit_format_failure: false,
                }
            }
            Err(err) => ToolExecutionResult {
                call_id: inv.call_id.clone(),
                tool_name: inv.tool_name.clone(),
                ok: false,
                output: err,
                provenance: Provenance::TrustedUser,
                is_edit_format_failure: false,
            },
        }
    }

    fn exec_edit_hashline(&self, inv: &ToolInvocation) -> ToolExecutionResult {
        let rel = inv
            .arguments
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let start = inv
            .arguments
            .get("start_anchor")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let end = inv
            .arguments
            .get("end_anchor")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let replacement = inv
            .arguments
            .get("replacement")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        let resolved = match self.safe_resolve(rel) {
            Ok(p) => p,
            Err(err) => {
                return ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: false,
                    output: err,
                    provenance: Provenance::TrustedUser,
                    is_edit_format_failure: false,
                };
            }
        };

        let content = match fs::read_to_string(&resolved) {
            Ok(c) => c,
            Err(e) => {
                return ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: false,
                    output: format!("failed to read '{rel}': {e}"),
                    provenance: Provenance::TrustedUser,
                    is_edit_format_failure: false,
                };
            }
        };

        match apply_hashline_replace(&content, start, end, replacement) {
            Ok(updated) => match fs::write(&resolved, &updated) {
                Ok(()) => ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: true,
                    output: format!("updated '{rel}' via hashline [{start}..={end}]"),
                    provenance: Provenance::WorkspaceFile {
                        path: rel.to_string(),
                    },
                    is_edit_format_failure: false,
                },
                Err(e) => ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: false,
                    output: format!("failed to write '{rel}': {e}"),
                    provenance: Provenance::TrustedUser,
                    is_edit_format_failure: false,
                },
            },
            Err(err) => ToolExecutionResult {
                call_id: inv.call_id.clone(),
                tool_name: inv.tool_name.clone(),
                ok: false,
                output: format!("hashline edit error: {err}"),
                provenance: Provenance::TrustedUser,
                is_edit_format_failure: true,
            },
        }
    }

    fn exec_edit_str_replace(&self, inv: &ToolInvocation) -> ToolExecutionResult {
        let rel = inv
            .arguments
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let old_text = inv
            .arguments
            .get("old_text")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let new_text = inv
            .arguments
            .get("new_text")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        let resolved = match self.safe_resolve(rel) {
            Ok(p) => p,
            Err(err) => {
                return ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: false,
                    output: err,
                    provenance: Provenance::TrustedUser,
                    is_edit_format_failure: false,
                };
            }
        };

        let content = match fs::read_to_string(&resolved) {
            Ok(c) => c,
            Err(e) => {
                return ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: false,
                    output: format!("failed to read '{rel}': {e}"),
                    provenance: Provenance::TrustedUser,
                    is_edit_format_failure: false,
                };
            }
        };

        match apply_str_replace(&content, old_text, new_text) {
            Ok(updated) => match fs::write(&resolved, &updated) {
                Ok(()) => ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: true,
                    output: format!("updated '{rel}' via str_replace"),
                    provenance: Provenance::WorkspaceFile {
                        path: rel.to_string(),
                    },
                    is_edit_format_failure: false,
                },
                Err(e) => ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: false,
                    output: format!("failed to write '{rel}': {e}"),
                    provenance: Provenance::TrustedUser,
                    is_edit_format_failure: false,
                },
            },
            Err(err) => ToolExecutionResult {
                call_id: inv.call_id.clone(),
                tool_name: inv.tool_name.clone(),
                ok: false,
                output: format!("str_replace edit error: {err}"),
                provenance: Provenance::TrustedUser,
                is_edit_format_failure: true,
            },
        }
    }

    fn exec_list(&self, inv: &ToolInvocation) -> ToolExecutionResult {
        let rel = inv
            .arguments
            .get("dir")
            .and_then(|v| v.as_str())
            .unwrap_or(".");
        match self.safe_resolve(rel).and_then(|p| {
            let mut names = Vec::new();
            for entry in fs::read_dir(&p).map_err(|e| format!("failed to list '{rel}': {e}"))? {
                let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
                names.push(entry.file_name().to_string_lossy().to_string());
            }
            names.sort();
            Ok(names.join("\n"))
        }) {
            Ok(output) => ToolExecutionResult {
                call_id: inv.call_id.clone(),
                tool_name: inv.tool_name.clone(),
                ok: true,
                output,
                provenance: Provenance::WorkspaceFile {
                    path: rel.to_string(),
                },
                is_edit_format_failure: false,
            },
            Err(err) => ToolExecutionResult {
                call_id: inv.call_id.clone(),
                tool_name: inv.tool_name.clone(),
                ok: false,
                output: err,
                provenance: Provenance::TrustedUser,
                is_edit_format_failure: false,
            },
        }
    }

    fn exec_command(&self, inv: &ToolInvocation) -> ToolExecutionResult {
        let cmd = inv
            .arguments
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        match Command::new("sh")
            .arg("-c")
            .arg(cmd)
            .current_dir(&self.workspace_root)
            .output()
        {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let combined = if stderr.is_empty() {
                    stdout.to_string()
                } else {
                    format!("{stdout}\n[stderr]\n{stderr}")
                };
                ToolExecutionResult {
                    call_id: inv.call_id.clone(),
                    tool_name: inv.tool_name.clone(),
                    ok: out.status.success(),
                    output: combined,
                    provenance: Provenance::WorkspaceFile {
                        path: format!("cmd:{cmd}"),
                    },
                    is_edit_format_failure: false,
                }
            }
            Err(e) => ToolExecutionResult {
                call_id: inv.call_id.clone(),
                tool_name: inv.tool_name.clone(),
                ok: false,
                output: format!("failed to spawn command: {e}"),
                provenance: Provenance::TrustedUser,
                is_edit_format_failure: false,
            },
        }
    }
}
