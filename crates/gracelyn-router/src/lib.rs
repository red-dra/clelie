//! Inner-loop polymorphic execution engine for Gracelyn.
//!
//! Coordinates:
//! - Prefix-safe context assembly & Polymorphic Prompt Assembling ([`context`])
//! - Real-time edit-grammar morphing (`str_replace` <-> `hashline`)
//! - CaMeL capability & Typestate proof authorization
//! - Rattle-inspired Open-Goal sensor loops ([`engine`])
//! - Multi-Model Pit-Crew Plays on one shared workbench ([`team`])

pub mod context;
pub mod engine;
pub mod team;
