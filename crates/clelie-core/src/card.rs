use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CardError {
    #[error("failed to read harness card at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse harness card at {path}: {source}")]
    Parse {
        path: String,
        #[source]
        source: toml::de::Error,
    },
    #[error("harness card '{0}' not found in registry")]
    NotFound(String),
    #[error("duplicate harness card id '{id}' in {path} (already defined in {first_path})")]
    DuplicateId {
        id: String,
        path: String,
        first_path: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Chatgpt,
    Agy,
    Anthropic,
    OpenaiCompat,
    Gemini,
    Mock,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditGrammar {
    /// Content-anchored line hashing (`11:a3| code`) to eliminate indentation & diff drift.
    Hashline,
    /// Exact block matching (`old_text` -> `new_text`).
    StrReplace,
    /// Unified diff / Codex-style patch blocks.
    ApplyPatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionParadigm {
    /// Turn-by-turn structured JSON tool calls (best for lookups & side-effect approvals).
    JsonReact,
    /// Programmatic Tool Calling / CodeAct inside a sandboxed interpreter.
    CodeAct,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleAffinity {
    Planner,
    Executor,
    FastExecutor,
    QuarantinedReader,
    VerifierFixer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivilegeTier {
    /// May emit plans and invoke approved side-effecting capabilities.
    Privileged,
    /// Restricted to untrusted data ingestion; cannot invoke sensitive sinks.
    Quarantined,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CarryOverFormat {
    StructuredFailureBrief,
    FullTranscript,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolProjectionConfig {
    pub primary_edit_grammar: EditGrammar,
    pub fallback_edit_grammar: EditGrammar,
    #[serde(default = "default_edit_failures")]
    pub max_edit_failures_before_morph: usize,
    #[serde(default = "default_max_tools")]
    pub max_tools_in_prefix: usize,
}

impl ToolProjectionConfig {
    pub fn new(primary_edit_grammar: EditGrammar, fallback_edit_grammar: EditGrammar) -> Self {
        Self {
            primary_edit_grammar,
            fallback_edit_grammar,
            max_edit_failures_before_morph: default_edit_failures(),
            max_tools_in_prefix: default_max_tools(),
        }
    }
}

fn default_edit_failures() -> usize {
    2
}

fn default_max_tools() -> usize {
    16
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionParadigmConfig {
    pub default: ActionParadigm,
    #[serde(default = "default_codeact_calls")]
    pub promote_to_codeact_tool_calls: usize,
    #[serde(default = "default_codeact_tokens")]
    pub promote_to_codeact_payload_tokens: usize,
    #[serde(default)]
    pub force_json_on_capabilities: Vec<String>,
}

impl Default for ExecutionParadigmConfig {
    fn default() -> Self {
        Self {
            default: ActionParadigm::JsonReact,
            promote_to_codeact_tool_calls: default_codeact_calls(),
            promote_to_codeact_payload_tokens: default_codeact_tokens(),
            force_json_on_capabilities: Vec::new(),
        }
    }
}

fn default_codeact_calls() -> usize {
    4
}

fn default_codeact_tokens() -> usize {
    8000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextBudgetConfig {
    pub advertised_window: usize,
    /// Empirical context-rot cliff where reasoning degrades (often far below advertised_window).
    pub effective_rot_cliff: usize,
    #[serde(default = "default_max_output_tokens")]
    pub max_output_tokens: usize,
    #[serde(default = "default_compaction_ratio")]
    pub compaction_trigger_ratio: f32,
    #[serde(default = "default_offload_bytes")]
    pub offload_tool_output_gt_bytes: usize,
    #[serde(default = "default_true")]
    pub inject_env_snapshot: bool,
}

impl ContextBudgetConfig {
    pub fn new(advertised_window: usize, effective_rot_cliff: usize) -> Self {
        Self {
            advertised_window,
            effective_rot_cliff,
            max_output_tokens: default_max_output_tokens(),
            compaction_trigger_ratio: default_compaction_ratio(),
            offload_tool_output_gt_bytes: default_offload_bytes(),
            inject_env_snapshot: default_true(),
        }
    }
}

fn default_max_output_tokens() -> usize {
    16_384
}

fn default_compaction_ratio() -> f32 {
    0.75
}

fn default_offload_bytes() -> usize {
    12_000
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EscalationPolicy {
    #[serde(default = "default_sensor_failures")]
    pub max_consecutive_sensor_failures: usize,
    #[serde(default)]
    pub escalate_to_card: Option<String>,
    #[serde(default = "default_carry_over")]
    pub carry_over_format: CarryOverFormat,
}

impl Default for EscalationPolicy {
    fn default() -> Self {
        Self {
            max_consecutive_sensor_failures: default_sensor_failures(),
            escalate_to_card: None,
            carry_over_format: default_carry_over(),
        }
    }
}

fn default_sensor_failures() -> usize {
    2
}

fn default_carry_over() -> CarryOverFormat {
    CarryOverFormat::StructuredFailureBrief
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecurityProfile {
    /// Dynamically randomizes prompt delimiters (Polymorphic Prompt Assembling).
    #[serde(default = "default_true")]
    pub polymorphic_prompt_delimiters: bool,
    pub privilege_tier: PrivilegeTier,
}

/// Declarative per-model adaptation profile ("Harness Card").
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessCard {
    pub id: String,
    pub provider: ProviderKind,
    pub model_name: String,
    #[serde(default)]
    pub base_url: Option<String>,
    #[serde(default)]
    pub api_key_env: Option<String>,
    #[serde(default)]
    pub role_affinity: Vec<RoleAffinity>,
    pub tool_projection: ToolProjectionConfig,
    pub execution_paradigm: ExecutionParadigmConfig,
    pub context_budget: ContextBudgetConfig,
    pub escalation_policy: EscalationPolicy,
    pub security: SecurityProfile,
}

impl HarnessCard {
    pub fn from_toml_str(source_label: &str, raw: &str) -> Result<Self, CardError> {
        toml::from_str(raw).map_err(|source| CardError::Parse {
            path: source_label.to_string(),
            source,
        })
    }

    pub fn from_toml_file(path: impl AsRef<Path>) -> Result<Self, CardError> {
        let path_ref = path.as_ref();
        let label = path_ref.display().to_string();
        let raw = fs::read_to_string(path_ref).map_err(|source| CardError::Io {
            path: label.clone(),
            source,
        })?;
        Self::from_toml_str(&label, &raw)
    }

    pub fn compaction_threshold_tokens(&self) -> usize {
        ((self.context_budget.effective_rot_cliff as f32)
            * self.context_budget.compaction_trigger_ratio) as usize
    }
}

/// In-memory registry of loaded HarnessCards.
#[derive(Debug, Default, Clone)]
pub struct CardRegistry {
    cards: HashMap<String, HarnessCard>,
}

impl CardRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load_dir(dir: impl AsRef<Path>) -> Result<Self, CardError> {
        let (registry, mut errors) = Self::load_dir_lossy(dir);
        if !errors.is_empty() {
            return Err(errors.remove(0));
        }
        Ok(registry)
    }

    /// Fault-tolerant, deterministic directory loader: sorts `.toml` files lexicographically,
    /// rejects duplicate card `id`s across files, and collects all per-file errors.
    pub fn load_dir_lossy(dir: impl AsRef<Path>) -> (Self, Vec<CardError>) {
        Self::load_dir_filtered(dir, |_| true)
    }

    pub fn load_dir_filtered(
        dir: impl AsRef<Path>,
        include: impl Fn(&Path) -> bool,
    ) -> (Self, Vec<CardError>) {
        let mut registry = Self::new();
        let mut errors = Vec::new();
        let dir_ref = dir.as_ref();
        let entries = match fs::read_dir(dir_ref) {
            Ok(rd) => rd,
            Err(source) => {
                errors.push(CardError::Io {
                    path: dir_ref.display().to_string(),
                    source,
                });
                return (registry, errors);
            }
        };

        let mut toml_paths = Vec::new();
        for entry in entries {
            match entry {
                Ok(entry) => {
                    let path = entry.path();
                    if path.extension().and_then(|e| e.to_str()) == Some("toml") && include(&path) {
                        toml_paths.push(path);
                    }
                }
                Err(source) => errors.push(CardError::Io {
                    path: dir_ref.display().to_string(),
                    source,
                }),
            }
        }
        toml_paths.sort();

        let mut seen_sources: HashMap<String, String> = HashMap::new();
        for path in toml_paths {
            match HarnessCard::from_toml_file(&path) {
                Ok(card) => {
                    let path_str = path.display().to_string();
                    if let Some(first_path) = seen_sources.get(&card.id) {
                        errors.push(CardError::DuplicateId {
                            id: card.id,
                            path: path_str,
                            first_path: first_path.clone(),
                        });
                    } else {
                        seen_sources.insert(card.id.clone(), path_str);
                        registry.register(card);
                    }
                }
                Err(err) => errors.push(err),
            }
        }
        (registry, errors)
    }

    pub fn register(&mut self, card: HarnessCard) {
        self.cards.insert(card.id.clone(), card);
    }

    pub fn get(&self, id: &str) -> Result<&HarnessCard, CardError> {
        self.cards
            .get(id)
            .ok_or_else(|| CardError::NotFound(id.to_string()))
    }

    pub fn list(&self) -> Vec<&HarnessCard> {
        let mut list: Vec<&HarnessCard> = self.cards.values().collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        list
    }
}
