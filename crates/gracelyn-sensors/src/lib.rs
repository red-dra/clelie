//! Rattle-inspired deterministic verification sensors for Gracelyn.
//!
//! Separates untrusted model *generation* from sound machine-checked *verification*.
//! Instead of dumping raw walls of logs, sensors emit structured [`goal::OpenGoal`]s
//! with explicit facts and anti-shortcut constraints.

pub mod builtin;
pub mod goal;
