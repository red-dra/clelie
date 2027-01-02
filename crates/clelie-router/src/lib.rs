//! Inner-loop polymorphic execution engine for Clelie.
//!
//! Coordinates:
//! - Prefix-safe context assembly & Polymorphic Prompt Assembling ([`context`])
//! - Real-time edit-grammar morphing (`str_replace` <-> `hashline`)
//! - CaMeL capability & Typestate proof authorization
//! - Rattle-inspired Open-Goal sensor loops ([`engine`])
//! - Multi-Model Pit-Crew Plays on one shared workbench ([`team`])

pub mod context;
mod discussion;
pub mod engine;
pub mod team;
mod window;
