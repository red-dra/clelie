//! Core canonical abstractions for the Clelie Polymorphic Agentic OS inner loop.
//!
//! These types define the invariant upward OS contract:
//! - [`card::HarnessCard`]: Declarative per-model adaptation profiles.
//! - [`ir::CanonicalTool`]: Model-agnostic capability IR projected downward into model-specific grammars.
//! - [`message::Message`]: Normalized multi-model conversation & tool-call structures.
//! - [`capability::CapabilitySet`]: CaMeL-inspired provenance, taint tracking, and monotonic privilege attenuation.
//! - [`proof`]: Compile-time Typestate proofs (zero-cost proof witnesses).

pub mod capability;
pub mod card;
pub mod handoff;
pub mod ir;
pub mod message;
pub mod process;
pub mod proof;
