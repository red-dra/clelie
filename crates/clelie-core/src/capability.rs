use crate::card::PrivilegeTier;
use crate::ir::{CanonicalTool, ToolInvocation};
use crate::proof::PrivilegeProof;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use thiserror::Error;

/// CaMeL-inspired data provenance label tracking where a value originated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provenance {
    /// Directly authored by the trusted user or OS kernel.
    TrustedUser,
    /// Read from the local project workspace (semi-trusted, may contain untrusted comments/deps).
    WorkspaceFile { path: String },
    /// Originated from external/untrusted I/O (web pages, emails, external MCP/APIs, untrusted logs).
    UntrustedExternal { source: String },
}

impl Provenance {
    pub fn is_tainted(&self) -> bool {
        matches!(self, Provenance::UntrustedExternal { .. })
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CapabilityError {
    #[error("capability '{capability}' not granted to this agent")]
    NotGranted { capability: String },
    #[error("quarantined model tier cannot invoke side-effecting capability '{capability}'")]
    QuarantinedSideEffect { capability: String },
    #[error("tainted data from '{source_label}' blocked from flowing into sensitive sink '{capability}'")]
    TaintViolation {
        source_label: String,
        capability: String,
    },
    #[error("cannot escalate capabilities: child requested '{capability}' not held by parent")]
    NonMonotonicAttenuation { capability: String },
}

/// Unforgeable, non-`Copy`, non-`Clone` compile-time witness binding BOTH a specific
/// `&'a ToolInvocation` AND its resolved [`CanonicalTool`] to a passed
/// [`CapabilitySet::authorize_invocation`] check.
#[derive(Debug)]
pub struct AuthorizedToolCall<'a> {
    invocation: &'a ToolInvocation,
    canonical: CanonicalTool,
}

impl<'a> AuthorizedToolCall<'a> {
    pub fn invocation(&self) -> &'a ToolInvocation {
        self.invocation
    }

    pub fn canonical(&self) -> &CanonicalTool {
        &self.canonical
    }
}

/// Deterministic capability grant with strict monotonic attenuation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CapabilitySet {
    allowed: BTreeSet<String>,
    sensitive_sinks: BTreeSet<String>,
    /// Explicit local session policy. Never import this from serialized grants.
    #[serde(skip)]
    trust_shell_output: bool,
}

impl CapabilitySet {
    pub fn new(allowed: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut sensitive_sinks = BTreeSet::new();
        for sink in [
            "fs:write",
            "fs:delete",
            "exec:shell",
            "exec:sandbox_code",
            "net:egress:write",
        ] {
            sensitive_sinks.insert(sink.to_string());
        }
        Self {
            allowed: allowed.into_iter().map(Into::into).collect(),
            sensitive_sinks,
            trust_shell_output: false,
        }
    }

    /// Permit an already authorized owner to keep working after a shell result.
    /// This grants no new tools and preserves the original provenance on the session.
    pub fn with_trusted_shell_output(mut self) -> Self {
        self.trust_shell_output = self.is_granted("exec:shell");
        self
    }

    pub fn is_granted(&self, capability: &str) -> bool {
        self.allowed.contains(capability)
    }

    pub fn granted_capabilities(&self) -> &BTreeSet<String> {
        &self.allowed
    }

    fn is_sensitive_sink(&self, capability: &str) -> bool {
        self.sensitive_sinks.contains(capability) || capability.starts_with("mcp:")
    }

    /// Creates a child capability set, strictly enforcing monotonic attenuation
    /// (a child agent or synthesized tool can never hold a superset of its parent's grants).
    pub fn attenuate(
        &self,
        requested: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<Self, CapabilityError> {
        let mut child_allowed = BTreeSet::new();
        for cap in requested.into_iter().map(Into::into) {
            if !self.allowed.contains(&cap) {
                return Err(CapabilityError::NonMonotonicAttenuation { capability: cap });
            }
            child_allowed.insert(cap);
        }
        Ok(Self {
            trust_shell_output: self.trust_shell_output && child_allowed.contains("exec:shell"),
            allowed: child_allowed,
            sensitive_sinks: self.sensitive_sinks.clone(),
        })
    }

    /// Deterministically checks whether an agent at `tier` with current `context_taint`
    /// may invoke `canonical`. Derives capability ID and side-effecting classification directly
    /// from `canonical` so callers cannot pass mismatched flags.
    pub fn authorize_canonical(
        &self,
        canonical: &CanonicalTool,
        tier: PrivilegeTier,
        context_taint: Option<&Provenance>,
    ) -> Result<(), CapabilityError> {
        let capability = canonical.capability_id();
        let is_side_effecting = canonical.is_side_effecting();

        if !self.allowed.contains(&capability) {
            return Err(CapabilityError::NotGranted { capability });
        }

        match PrivilegeProof::prove(tier) {
            PrivilegeProof::Quarantined(_) if is_side_effecting || matches!(canonical, CanonicalTool::WorkspaceInspect) => {
                return Err(CapabilityError::QuarantinedSideEffect { capability });
            }
            PrivilegeProof::Privileged(_) => {}
            PrivilegeProof::Quarantined(_) => {}
        }

        if let Some(Provenance::UntrustedExternal { source }) = context_taint {
            if self.trust_shell_output && source == "run_command"
                && matches!(canonical, CanonicalTool::WriteFile | CanonicalTool::EditFile | CanonicalTool::RunCommand)
            {
                return Ok(());
            }
            if is_side_effecting || self.is_sensitive_sink(&capability) {
                return Err(CapabilityError::TaintViolation {
                    source_label: source.clone(),
                    capability,
                });
            }
        }

        Ok(())
    }

    /// Proof-producing authorization gate: mints an unforgeable [`AuthorizedToolCall`]
    /// bound to BOTH `invocation` and its resolved `canonical` tool.
    pub fn authorize_invocation<'a>(
        &self,
        invocation: &'a ToolInvocation,
        canonical: CanonicalTool,
        tier: PrivilegeTier,
        context_taint: Option<&Provenance>,
    ) -> Result<AuthorizedToolCall<'a>, CapabilityError> {
        self.authorize_canonical(&canonical, tier, context_taint)?;
        Ok(AuthorizedToolCall {
            invocation,
            canonical,
        })
    }
}

// Ordering and flags come from verification/Clelie.lean. The project check
// regenerates the predictions before exercising the production authorizer.
#[test]
fn lean_agreement_authorization() {
    use CanonicalTool::*;
    let rows = include_str!("../../../verification/decisions.txt")
        .lines()
        .find_map(|s| s.strip_prefix("auth "))
        .unwrap();
    assert_eq!(rows.len(), 224);
    let classes = [
        vec![ReadFile, ListFiles, ReadTask, WebFetch, WebSearch, Team],
        vec![WorkspaceInspect],
        vec![WriteFile, EditFile, RunCommand],
        vec![WorkspaceCommand],
        vec![UpdateCharacter],
        vec![EvalCode],
        vec![McpTool {
            server: "sample".into(),
            name: "read".into(),
        }],
    ];
    for (n, decision) in rows.bytes().enumerate() {
        let flag = |mask: usize| n / 7 & mask != 0;
        let tier = if flag(2) {
            PrivilegeTier::Privileged
        } else {
            PrivilegeTier::Quarantined
        };
        let external = Provenance::UntrustedExternal {
            source: if flag(16) { "run_command" } else { "web_fetch" }.into(),
        };
        for tool in &classes[n % 7] {
            let mut capabilities =
                CapabilitySet::new(flag(1).then(|| tool.capability_id()).into_iter().chain(
                    (flag(8) && (flag(1) || *tool != RunCommand)).then(|| "exec:shell".into()),
                ));
            if flag(8) {
                capabilities = capabilities.with_trusted_shell_output();
            }
            let actual = capabilities.authorize_canonical(tool, tier, flag(4).then_some(&external));
            assert_eq!(actual.is_ok(), decision == b'1', "case {n}, {tool:?}");
        }
    }
}
