//! Polymorphic tool & edit projectors for Clelie.
//!
//! Compiles canonical OS capabilities ([`clelie_core::ir::CanonicalTool`]) into
//! model-adapted tool schemas (`hashline`, `str_replace`, `apply_patch`, `codeact`)
//! and executes file mutations with deterministic verification and structured diagnostics.

pub mod apply_patch;
pub mod hashline;
pub mod projector;
pub mod str_replace;
