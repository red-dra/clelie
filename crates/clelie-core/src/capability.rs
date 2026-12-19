use crate::card::PrivilegeTier;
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
    /// Originated from external/untrusted I/O (web pages, emails, external APIs, untrusted logs).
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

/// Unforgeable compile-time witness proving a tool call passed [`CapabilitySet::authorize_proof`].
/// Required by `ToolProjector::execute`, making unauthorized tool execution a compile error.
#[derive(Debug, Clone, Copy)]
pub struct AuthorizedToolCall(());

const _: () = {
    assert!(std::mem::size_of::<AuthorizedToolCall>() == 0);
};

/// Deterministic capability grant with strict monotonic attenuation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CapabilitySet {
    allowed: BTreeSet<String>,
    sensitive_sinks: BTreeSet<String>,
}

impl CapabilitySet {
    pub fn new(allowed: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut sensitive_sinks = BTreeSet::new();
        for sink in ["exec:shell", "net:egress:write", "fs:delete"] {
            sensitive_sinks.insert(sink.to_string());
        }
        Self {
            allowed: allowed.into_iter().map(Into::into).collect(),
            sensitive_sinks,
        }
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
            allowed: child_allowed,
            sensitive_sinks: self.sensitive_sinks.clone(),
        })
    }

    /// Deterministically checks whether an agent at `tier` with current `context_taint`
    /// may invoke `capability`.
    pub fn authorize(
        &self,
        capability: &str,
        is_side_effecting: bool,
        tier: PrivilegeTier,
        context_taint: Option<&Provenance>,
    ) -> Result<(), CapabilityError> {
        if !self.allowed.contains(capability) {
            return Err(CapabilityError::NotGranted {
                capability: capability.to_string(),
            });
        }

        if tier == PrivilegeTier::Quarantined && is_side_effecting {
            return Err(CapabilityError::QuarantinedSideEffect {
                capability: capability.to_string(),
            });
        }

        if let Some(Provenance::UntrustedExternal { source }) = context_taint {
            if self.sensitive_sinks.contains(capability) {
                return Err(CapabilityError::TaintViolation {
                    source_label: source.clone(),
                    capability: capability.to_string(),
                });
            }
        }

        Ok(())
    }

    /// Proof-producing authorization gate: mints an unforgeable [`AuthorizedToolCall`] witness
    /// ONLY when capability grant, privilege tier, and CaMeL taint rules all hold.
    pub fn authorize_proof(
        &self,
        capability: &str,
        is_side_effecting: bool,
        tier: PrivilegeTier,
        context_taint: Option<&Provenance>,
    ) -> Result<AuthorizedToolCall, CapabilityError> {
        self.authorize(capability, is_side_effecting, tier, context_taint)?;
        Ok(AuthorizedToolCall(()))
    }
}
