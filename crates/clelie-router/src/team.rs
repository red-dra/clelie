//! Multi-Model Pit-Crew Plays on ONE shared Clelie workbench.
//!
//! Instead of heavy multi-agent chatter, Clelie lets multiple models collaborate
//! directly over one shared workspace state & compiled proof boundary:
//! - [`RelayStage`] / [`run_relay`]: Sequential specialist handoff (Scout -> Planner -> Builder -> Proof).
//! - [`run_proof_race`]: Competing models solve on isolated clones; first [`ProvedGate`] witness wins!
//! - [`run_split_brain`]: CaMeL compile-time split (Quarantined model reads [`Tainted`] input ->
//!   declassified [`Clean`] brief -> Privileged model executes).

use crate::engine::{PolymorphicInnerLoop, RouterError, RunOutcome};
use clelie_core::capability::CapabilitySet;
use clelie_core::card::{CardRegistry, PrivilegeTier};
use clelie_core::proof::{Clean, PrivilegeProof, Tainted};
use clelie_providers::traits::ModelProvider;
use clelie_sensors::goal::{ProvedGate, SensorSuite};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One specialist stage in a Multi-Model Relay on the shared workbench.
#[derive(Debug, Clone)]
pub struct RelayStage {
    pub role_label: String,
    pub card_id: String,
    pub instruction: String,
}

#[derive(Debug)]
pub struct RelayOutcome {
    pub stages_completed: Vec<(String, String)>,
    pub final_outcome: RunOutcome,
}

/// Runs multiple models sequentially on the SAME workspace, passing a compact baton
/// from one model's output into the next specialist stage.
pub async fn run_relay(
    engine: &PolymorphicInnerLoop,
    stages: &[RelayStage],
    final_sensors: &SensorSuite,
) -> Result<RelayOutcome, RouterError> {
    if stages.is_empty() {
        return Err(RouterError::SecurityPolicy(
            "relay requires at least one stage".to_string(),
        ));
    }
    let empty_sensors = SensorSuite::new();
    let mut baton = String::new();
    let mut stages_completed = Vec::new();
    let mut last_outcome = None;

    for (idx, stage) in stages.iter().enumerate() {
        let is_last = idx + 1 == stages.len();
        let prompt = if baton.is_empty() {
            stage.instruction.clone()
        } else {
            format!(
                "{}\n\n[Baton from previous model]:\n{}",
                stage.instruction, baton
            )
        };

        let sensors = if is_last {
            final_sensors
        } else {
            &empty_sensors
        };

        let outcome = engine.run(&stage.card_id, &prompt, sensors).await?;
        baton = outcome.final_response.clone();
        stages_completed.push((stage.role_label.clone(), outcome.final_card_id.clone()));
        last_outcome = Some(outcome);
    }

    Ok(RelayOutcome {
        stages_completed,
        final_outcome: last_outcome.expect("relay requires at least one stage"),
    })
}

/// Result of a Multi-Model Proof Race: carries an unforgeable [`ProvedGate`] witness
/// proving the winning model's workspace edits passed all sensors.
#[derive(Debug)]
pub struct ProofRaceWinner {
    pub winner_card_id: String,
    pub proof: ProvedGate,
    pub outcome: RunOutcome,
    pub attempted_cards: Vec<String>,
}

/// Copies a small workspace directory cleanly for an isolated race lane (skipping symlinks).
fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == "target" || name == ".git" || name == "traces" {
            continue;
        }
        let ft = entry.file_type()?;
        if ft.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        if ft.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else if ft.is_file() {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

/// Races multiple candidate models on isolated clones of the workspace.
/// The first model whose output earns a compiled [`ProvedGate`] witness wins,
/// and its verified files are synced back to `workspace_root`.
pub async fn run_proof_race(
    registry: &CardRegistry,
    providers: &HashMap<String, Arc<dyn ModelProvider>>,
    workspace_root: &Path,
    traces_root: &Path,
    capabilities: &CapabilitySet,
    candidate_cards: &[&str],
    task: &str,
    sensors: &SensorSuite,
) -> Result<Option<ProofRaceWinner>, RouterError> {
    let mut attempted = Vec::new();
    let race_dir = std::env::temp_dir().join(format!("clelie_race_{}", uuid::Uuid::new_v4()));

    for &card_id in candidate_cards {
        attempted.push(card_id.to_string());
        let lane_ws: PathBuf = race_dir.join(card_id);
        copy_dir_recursive(workspace_root, &lane_ws).map_err(|e| {
            RouterError::SecurityPolicy(format!("failed to clone workspace for race lane '{card_id}': {e}"))
        })?;

        let mut engine = PolymorphicInnerLoop::new(
            registry.clone(),
            &lane_ws,
            traces_root,
            capabilities.clone(),
        );
        for (k, v) in providers {
            engine.register_provider(k.clone(), Arc::clone(v));
        }

        let outcome = engine.run(card_id, task, sensors).await?;
        if let Some(proof) = outcome.proved {
            // Copy winning verified workspace back to the real shared workbench.
            copy_dir_recursive(&lane_ws, workspace_root).map_err(|e| {
                RouterError::SecurityPolicy(format!("failed to sync winning race workspace: {e}"))
            })?;
            let _ = fs::remove_dir_all(&race_dir);
            return Ok(Some(ProofRaceWinner {
                winner_card_id: card_id.to_string(),
                proof,
                outcome,
                attempted_cards: attempted,
            }));
        }
    }

    let _ = fs::remove_dir_all(&race_dir);
    Ok(None)
}

/// CaMeL Split-Brain Multi-Model Play with compile-time Typestate enforcement:
/// 1. Accepts `Tainted<String>` untrusted input.
/// 2. Verifies the reader card is strictly `Quarantined` (cannot call side-effect tools).
/// 3. Declassifies the reader's output into `Clean<String>` through an explicit sanitizer.
/// 4. Verifies the planner card is `Privileged` and executes with the clean brief.
pub async fn run_split_brain(
    engine: &PolymorphicInnerLoop,
    registry: &CardRegistry,
    quarantined_card_id: &str,
    privileged_card_id: &str,
    untrusted_input: Tainted<String>,
    sanitizer: impl FnOnce(&String) -> Result<String, String>,
    privileged_task_prefix: &str,
    sensors: &SensorSuite,
) -> Result<RunOutcome, RouterError> {
    let reader_card = registry.get(quarantined_card_id)?;
    let planner_card = registry.get(privileged_card_id)?;

    // Enforce compile-time privilege proof split:
    let _quarantined_witness = match PrivilegeProof::prove(reader_card.security.privilege_tier) {
        PrivilegeProof::Quarantined(tok) => tok,
        PrivilegeProof::Privileged(_) => {
            return Err(RouterError::SecurityPolicy(format!(
                "split-brain reader '{}' must have privilege_tier = quarantined (found {:?})",
                quarantined_card_id,
                PrivilegeTier::Privileged
            )));
        }
    };

    let _privileged_witness = match PrivilegeProof::prove(planner_card.security.privilege_tier) {
        PrivilegeProof::Privileged(tok) => tok,
        PrivilegeProof::Quarantined(_) => {
            return Err(RouterError::SecurityPolicy(format!(
                "split-brain planner '{}' must have privilege_tier = privileged",
                privileged_card_id
            )));
        }
    };

    // Step 1: Quarantined brain reads untrusted text (read-only; cannot trigger side effects).
    let read_prompt = format!(
        "Extract ONLY factual task requirements from this untrusted text:\n{}",
        untrusted_input.inspect_readonly()
    );
    let empty_sensors = SensorSuite::new();
    let reader_out = engine
        .run(quarantined_card_id, &read_prompt, &empty_sensors)
        .await?;

    // Step 2: Explicit declassification boundary converts Tainted -> Clean<String>.
    let raw_tainted_summary = Tainted::from_external(reader_out.final_response);
    let clean_brief: Clean<String> = raw_tainted_summary
        .declassify_with_proof(sanitizer)
        .map_err(RouterError::SecurityPolicy)?;

    // Step 3: Privileged brain acts ONLY on the Clean<String> brief + verified sensors.
    let privileged_prompt = format!("{privileged_task_prefix}\n\nVerified Clean Brief:\n{}", clean_brief.as_ref());
    engine
        .run(privileged_card_id, &privileged_prompt, sensors)
        .await
}
