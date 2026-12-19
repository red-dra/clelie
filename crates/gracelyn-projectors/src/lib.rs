//! Polymorphic tool & edit projectors for Gracelyn.
//!
//! Compiles canonical OS capabilities ([`gracelyn_core::ir::CanonicalTool`]) into
//! model-adapted tool schemas (`hashline`, `str_replace`, `apply_patch`, `codeact`)
//! and executes file mutations with deterministic verification and structured diagnostics.

pub mod hashline;
pub mod projector;
pub mod str_replace;
