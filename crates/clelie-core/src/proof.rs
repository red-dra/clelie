//! Compiled Proofs (Level 1 — Rust Typestate & Zero-Cost Proof Witnesses).
//!
//! Instead of spot-checking a few cases with unit tests, invalid security and
//! state transitions are made **unrepresentable at compile time**:
//! - [`Tainted<T>`] cannot be passed where [`Clean<T>`] is required.
//! - [`QuarantinedToken`] cannot unlock [`PrivilegedToken`] sensitive sinks.
//! - Proof witnesses are zero-sized (`size_of == 0`), adding zero runtime cost.

use crate::card::PrivilegeTier;
use std::marker::PhantomData;

/// Marker: value is trusted (authored by user/OS or explicitly declassified).
#[derive(Debug, Clone, Copy)]
pub struct CleanTag;

/// Marker: value came from untrusted external I/O (web, email, raw external logs).
#[derive(Debug, Clone, Copy)]
pub struct TaintedTag;

/// Typestate wrapper separating trusted data from tainted external data at compile time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tagged<T, State> {
    value: T,
    _state: PhantomData<State>,
}

pub type Clean<T> = Tagged<T, CleanTag>;
pub type Tainted<T> = Tagged<T, TaintedTag>;

impl<T> Clean<T> {
    /// Mints trusted data from a verified user or OS kernel source.
    pub fn from_trusted(value: T) -> Self {
        Self {
            value,
            _state: PhantomData,
        }
    }

    pub fn into_inner(self) -> T {
        self.value
    }

    pub fn as_ref(&self) -> &T {
        &self.value
    }
}

impl<T> Tainted<T> {
    /// Marks raw external data as tainted. It can NEVER be passed to a `Clean<T>` sink
    /// without passing through [`Tainted::declassify_with_proof`].
    pub fn from_external(value: T) -> Self {
        Self {
            value,
            _state: PhantomData,
        }
    }

    pub fn inspect_readonly(&self) -> &T {
        &self.value
    }

    /// Explicit, auditable declassification gate: extracts a clean typed fact using a
    /// deterministic sanitizer/parser function (never raw unchecked passthrough).
    pub fn declassify_with_proof<U, E>(
        self,
        sanitizer: impl FnOnce(&T) -> Result<U, E>,
    ) -> Result<Clean<U>, E> {
        let clean = sanitizer(&self.value)?;
        Ok(Clean::from_trusted(clean))
    }
}

/// Zero-sized compile-time witness proving the active model holds Privileged authority.
/// Private field prevents forging outside [`PrivilegeProof::prove`].
#[derive(Debug, Clone, Copy)]
pub struct PrivilegedToken(());

/// Zero-sized compile-time witness proving the active model is strictly Quarantined.
#[derive(Debug, Clone, Copy)]
pub struct QuarantinedToken(());

/// Exhaustive compile-time privilege split (CaMeL Dual-Tier Proof).
#[derive(Debug, Clone, Copy)]
pub enum PrivilegeProof {
    Privileged(PrivilegedToken),
    Quarantined(QuarantinedToken),
}

impl PrivilegeProof {
    pub fn prove(tier: PrivilegeTier) -> Self {
        match tier {
            PrivilegeTier::Privileged => PrivilegeProof::Privileged(PrivilegedToken(())),
            PrivilegeTier::Quarantined => PrivilegeProof::Quarantined(QuarantinedToken(())),
        }
    }
}

/// Proof-gated CaMeL Split-Brain handoff witness:
/// Compiles ONLY when the caller proves:
/// 1. The payload has been declassified into `Clean<String>`,
/// 2. The reader held a `QuarantinedToken`, AND
/// 3. The downstream executor holds a `PrivilegedToken`.
pub fn prove_split_brain_handoff<'a>(
    clean_brief: &'a Clean<String>,
    _reader_proof: QuarantinedToken,
    _planner_proof: PrivilegedToken,
) -> &'a str {
    clean_brief.as_ref()
}

/// Polymorphic Prompt Assembling (PPA) boundary guard:
/// wraps untrusted tool outputs in session-unique delimiters and strips any forged
/// closing delimiter sequences so prompt-injection payloads cannot break out of data blocks.
#[derive(Debug, Clone)]
pub struct PpaBoundary {
    tag: String,
}

impl PpaBoundary {
    pub fn new(tag: impl Into<String>) -> Self {
        let candidate = tag.into();
        let valid = !candidate.is_empty()
            && candidate
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        let tag = if valid {
            candidate
        } else {
            "CLELIE_BOUNDARY".to_string()
        };
        Self { tag }
    }

    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Sanitizes any forged delimiter occurrences (case-insensitively) and wraps the payload as inert data.
    pub fn wrap_untrusted_output(&self, raw: &str) -> String {
        let tag_bytes = self.tag.as_bytes();
        let tag_len = tag_bytes.len();
        let bytes = raw.as_bytes();
        let mut scrubbed = String::with_capacity(raw.len());
        let mut last = 0;
        let mut i = 0;
        while i + tag_len <= bytes.len() {
            if bytes[i..i + tag_len].eq_ignore_ascii_case(tag_bytes) {
                scrubbed.push_str(&raw[last..i]);
                scrubbed.push_str("[SCRUBBED_BOUNDARY_NONCE]");
                i += tag_len;
                last = i;
            } else {
                i += 1;
            }
        }
        scrubbed.push_str(&raw[last..]);
        format!("<{0}>\n{scrubbed}\n</{0}>", self.tag)
    }
}

mod workspace;
pub use workspace::{VerifiedWorkspacePath, WorkspaceRoot};

// --- Compile-time zero-overhead witness proofs (checked by rustc on every build!) ---
const _: () = {
    assert!(std::mem::size_of::<PrivilegedToken>() == 0);
    assert!(std::mem::size_of::<QuarantinedToken>() == 0);
    assert!(std::mem::size_of::<Clean<u64>>() == std::mem::size_of::<u64>());
    assert!(std::mem::size_of::<Tainted<u64>>() == std::mem::size_of::<u64>());
};
