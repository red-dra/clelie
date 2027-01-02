//! Multi-Model Pit-Crew Plays on ONE shared Clelie workbench.
//!
//! Instead of heavy multi-agent chatter, Clelie lets multiple models collaborate
//! directly over one shared workspace state & compiled proof boundary:
//! - [`RelayStage`] / [`run_relay`] / [`run_relay_with_session`]: Sequential specialist handoff.
//! - [`run_proof_race`]: Competing models solve on isolated clones; first [`ProvedGate`] witness wins!
//! - [`run_split_brain`]: CaMeL compile-time split (Quarantined model reads [`Tainted`] input ->
//!   declassified [`Clean`] brief -> Privileged model executes).

use crate::discussion::Discussion;
use crate::engine::{PolymorphicInnerLoop, RouterError, RunOutcome, SessionMemory};
use clelie_core::capability::{CapabilitySet, Provenance};
use clelie_core::card::{CardRegistry, PrivilegeTier};
use clelie_core::proof::{prove_split_brain_handoff, Clean, PrivilegeProof, Tainted};
use clelie_providers::traits::ModelProvider;
use clelie_sensors::goal::{ProvedGate, SensorSuite};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::os::unix::fs::{symlink, DirBuilderExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

const MAX_RELATIVE_SYMLINK_HOPS: usize = 8;
const RELAY_NOTE_CHARS: usize = 2_048;

fn make_dirs_owner_writable(path: &Path) {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_dir() {
            let mode = meta.permissions().mode();
            if mode & 0o700 != 0o700 {
                let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700));
            }
            if let Ok(rd) = fs::read_dir(path) {
                for entry in rd.flatten() {
                    make_dirs_owner_writable(&entry.path());
                }
            }
        }
    }
}

fn remove_dir_all_writable(path: &Path) -> std::io::Result<()> {
    make_dirs_owner_writable(path);
    fs::remove_dir_all(path)
}

/// RAII temporary directory guard ensuring `/tmp/clelie_race_*` is always deleted on exit/panic.
struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = remove_dir_all_writable(&self.0);
    }
}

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

/// Runs multiple models sequentially on the SAME workspace with fresh session memory.
pub async fn run_relay(
    engine: &PolymorphicInnerLoop,
    stages: &[RelayStage],
    final_sensors: &SensorSuite,
) -> Result<RelayOutcome, RouterError> {
    let mut session = SessionMemory::new();
    run_relay_with_session(engine, &mut session, "", stages, final_sensors).await
}

/// Runs multiple models sequentially on the SAME workspace while preserving prior
/// conversation context from `session.messages`, updating `session.messages` on successful
/// completion, AND monotonically propagating `session.active_taint` across every stage.
pub async fn run_relay_with_session(
    engine: &PolymorphicInnerLoop,
    session: &mut SessionMemory,
    user_task: &str,
    stages: &[RelayStage],
    final_sensors: &SensorSuite,
) -> Result<RelayOutcome, RouterError> {
    if stages.is_empty() {
        return Err(RouterError::SecurityPolicy(
            "relay requires at least one stage".to_string(),
        ));
    }
    let empty_sensors = SensorSuite::new();
    let mut notes = Vec::new();
    let mut stages_completed = Vec::new();
    let recorded_task = if user_task.trim().is_empty() { &stages[0].instruction } else { user_task };

    for (idx, stage) in stages.iter().enumerate() {
        let is_last = idx + 1 == stages.len();
        let sensors = if is_last {
            final_sensors
        } else {
            &empty_sensors
        };

        // The inner loop propagates taint immediately. Only this outer
        // conversation commits the user's actual prompt and result.
        let outcome = match engine
            .run_loop(
                &stage.card_id,
                session,
                &stage.instruction,
                sensors,
                &peer_notes(&notes, RELAY_NOTE_CHARS),
                Discussion::default(),
            )
            .await
        {
            Ok(outcome) => outcome,
            Err(error) => {
                session.remember(recorded_task, Err(&error));
                return Err(error);
            }
        };
        stages_completed.push((stage.role_label.clone(), outcome.final_card_id.clone()));

        if is_last || !outcome.success {
            session.remember(recorded_task, Ok(&outcome));
            return Ok(RelayOutcome { stages_completed, final_outcome: outcome });
        }

        notes.push(PeerNote::new(idx + 1, &outcome.final_card_id, &outcome.final_response));
    }
    unreachable!("nonempty stages always include a final stage")
}

/// Each selected model contributes once before optional consultation and handoff.
/// Only the public answer is added to the next request's history.
pub async fn run_discussion(
    engine: &PolymorphicInnerLoop,
    session: &mut SessionMemory,
    task: &str,
    participants: &[String],
    sensors: &SensorSuite,
    on_contribution: &(dyn Fn(&str, &str) + Sync),
) -> Result<RunOutcome, RouterError> {
    let round = session.messages.len() / 2;
    run_crew(engine, session, task, participants, sensors, on_contribution, round).await
}

/// World conversations manage their own history and rotation.
pub async fn run_crew(
    engine: &PolymorphicInnerLoop,
    session: &mut SessionMemory,
    task: &str,
    participants: &[String],
    sensors: &SensorSuite,
    on_contribution: &(dyn Fn(&str, &str) + Sync),
    round: usize,
) -> Result<RunOutcome, RouterError> {
    let engine = engine.clone().without_model_escalation();
    let mut discussion = Discussion::new(engine.registry(), participants, on_contribution)?;
    let presenter = discussion.invite_all(round);
    engine.run_conversation(&presenter, session, task, sensors, discussion).await
}

/// Explicit opt-in for callers that want only model-initiated consultation.
pub async fn run_on_demand(
    engine: &PolymorphicInnerLoop,
    session: &mut SessionMemory,
    task: &str,
    participants: &[String],
    sensors: &SensorSuite,
    on_contribution: &(dyn Fn(&str, &str) + Sync),
) -> Result<RunOutcome, RouterError> {
    let engine = engine.clone().without_model_escalation();
    let discussion = Discussion::new(engine.registry(), participants, on_contribution)?;
    engine.run_conversation(&participants[0], session, task, sensors, discussion).await
}

pub(crate) const NOTE_BUDGET: usize = 8_192;

pub(crate) struct PeerNote {
    stage: usize,
    pub(super) card: String,
    text: String,
    verbatim: bool,
}

impl PeerNote {
    pub(super) fn verbatim(mut self) -> Self {
        self.verbatim = true;
        self
    }

    pub(crate) fn new(stage: usize, card: &str, text: &str) -> Self {
        Self {
            stage,
            card: card.to_owned(),
            text: text.trim().chars().take(NOTE_BUDGET + 1).collect(),
            // A longer report ends mid-record. It cannot be reinterpreted.
            verbatim: text.trim().chars().nth(NOTE_BUDGET).is_some(),
        }
    }
}

/// Short contributions release their unused space to longer ones. If the
/// total exceeds the budget, divide the remainder fairly and retain order.
pub(crate) fn peer_notes(notes: &[PeerNote], per_note_cap: usize) -> String {
    let mut sizes: Vec<_> = notes.iter().map(|note| {
        note.text.chars().take(per_note_cap).count()
    }).collect();
    sizes.sort_unstable();
    let mut remaining = NOTE_BUDGET;
    let mut limit = per_note_cap;
    for (i, size) in sizes.into_iter().enumerate() {
        let share = remaining / (notes.len() - i);
        if size > share {
            limit = share;
            break;
        }
        remaining -= size;
    }
    let mut encoded = String::new();
    for note in notes {
        let mut chars = note.text.chars();
        let excerpt = if note.verbatim { None } else {
            clelie_core::handoff::compact(&note.text, limit)
        };
        let projected = excerpt.is_some();
        let body = excerpt.unwrap_or_else(|| chars.by_ref().take(limit).collect::<String>());
        // JSON lines prevent embedded newlines from impersonating another speaker.
        let value = serde_json::json!({
            "stage": note.stage,
            "card": note.card,
            "note": body,
            "truncated": projected || chars.next().is_some(),
        });
        encoded.push_str(&value.to_string());
        encoded.push('\n');
    }
    encoded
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

/// Excludes `.git` anywhere, and excludes top-level (`depth == 0`) build/trace directories
/// (`target`, `traces`) without dropping nested source folders like `src/target/` or `pkg/traces/`.
fn is_excluded_entry(name: &std::ffi::OsStr, depth: usize) -> bool {
    name == ".git" || (depth == 0 && (name == "target" || name == "traces"))
}

/// Recursively resolves `rel_target` from `base_dir_canon` (a canonical directory inside `root_canon`),
/// following any intermediate or leaf relative symlinks up to `hops_left` without requiring the final
/// target to exist on disk (so intra-workspace symlinks into `.git/*`, `target/*`, or future paths
/// behave identically in `workspace_root` and `lane_ws`), while rejecting any absolute, escaping,
/// unreadable, or cyclic symlink chain.
fn resolve_intra_root_relative_target(
    base_dir_canon: &Path,
    rel_target: &Path,
    root_canon: &Path,
    hops_left: usize,
) -> Option<PathBuf> {
    if !rel_target.is_relative() || !base_dir_canon.starts_with(root_canon) {
        return None;
    }
    let mut acc = base_dir_canon.to_path_buf();
    for comp in rel_target.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !acc.pop() || !acc.starts_with(root_canon) {
                    return None;
                }
            }
            Component::Normal(part) => {
                acc.push(part);
                match fs::symlink_metadata(&acc) {
                    Ok(meta) if meta.file_type().is_symlink() => {
                        if hops_left == 0 {
                            return None;
                        }
                        let hop_target = fs::read_link(&acc).ok()?;
                        let hop_parent = acc.parent()?;
                        acc = resolve_intra_root_relative_target(
                            hop_parent,
                            &hop_target,
                            root_canon,
                            hops_left - 1,
                        )?;
                    }
                    Ok(_) => {
                        if !acc.starts_with(root_canon) {
                            return None;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        if !acc.starts_with(root_canon) {
                            return None;
                        }
                    }
                    Err(_) => return None,
                }
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if acc.starts_with(root_canon) {
        Some(acc)
    } else {
        None
    }
}

/// Symmetric intra-workspace relative symlink validator used identically across `copy_dir_recursive_at`
/// and both passes of `sync_dir_exact_at`.
fn verified_intra_root_symlink(
    parent_dir: &Path,
    link_path: &Path,
    root_canon: &Path,
) -> Option<PathBuf> {
    let target = fs::read_link(link_path).ok()?;
    if !target.is_relative() {
        return None;
    }
    let parent_canon = parent_dir.canonicalize().ok()?;
    resolve_intra_root_relative_target(&parent_canon, &target, root_canon, MAX_RELATIVE_SYMLINK_HOPS)?;
    Some(target)
}

/// Copies a workspace directory cleanly for an isolated race lane, preserving verified
/// intra-workspace relative symlinks (e.g. `node_modules/.bin/*`) while skipping escaping symlinks.
fn copy_dir_recursive_at(
    src_root_canon: &Path,
    src: &Path,
    dst: &Path,
    depth: usize,
    skip_canonical: Option<&Path>,
) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if is_excluded_entry(&name, depth) {
            continue;
        }
        let ft = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(&name);

        if ft.is_symlink() {
            if let Some(rel_target) = verified_intra_root_symlink(src, &src_path, src_root_canon) {
                symlink(&rel_target, &dst_path)?;
            }
            continue;
        }
        if let Some(skip) = skip_canonical {
            if src_path.canonicalize().ok().as_deref() == Some(skip) {
                continue;
            }
        }
        if ft.is_dir() {
            copy_dir_recursive_at(src_root_canon, &src_path, &dst_path, depth + 1, skip_canonical)?;
        } else if ft.is_file() {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn remove_dir_preserving_skip(
    dir: &Path,
    skip_canon: &Path,
    root_canon: &Path,
) -> std::io::Result<()> {
    if dir.canonicalize().ok().as_deref() == Some(skip_canon) {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let ft = entry.file_type()?;
        let p = entry.path();
        if ft.is_symlink() {
            if verified_intra_root_symlink(dir, &p, root_canon).is_some() {
                fs::remove_file(&p)?;
            }
            continue;
        }
        if let Ok(p_canon) = p.canonicalize() {
            if p_canon == skip_canon {
                continue;
            }
            if ft.is_dir() && skip_canon.starts_with(&p_canon) {
                remove_dir_preserving_skip(&p, skip_canon, root_canon)?;
                continue;
            }
        }
        if ft.is_dir() {
            remove_dir_all_writable(&p)?;
        } else if ft.is_file() {
            fs::remove_file(&p)?;
        }
    }
    Ok(())
}

/// Synchronizes a verified winning lane back to `dst`, mirroring file additions, edits, deletions,
/// and verified intra-workspace relative symlinks. Uses `fs::symlink_metadata` exclusively on
/// destination paths so symlinks in `dst` are NEVER followed out of `workspace_root`.
pub fn sync_dir_exact(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    let src_root_canon = src.canonicalize()?;
    let dst_root_canon = dst.canonicalize()?;
    sync_dir_exact_at(&src_root_canon, &dst_root_canon, src, dst, 0, None)
}

fn sync_dir_exact_at(
    src_root_canon: &Path,
    dst_root_canon: &Path,
    src: &Path,
    dst: &Path,
    depth: usize,
    skip_dst_canonical: Option<&Path>,
) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    let mut src_names: HashSet<OsString> = HashSet::new();

    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if is_excluded_entry(&name, depth) {
            continue;
        }
        let ft = entry.file_type()?;
        let src_path = entry.path();
        let dst_path = dst.join(&name);

        if let Some(skip) = skip_dst_canonical {
            if let Ok(dst_canon) = dst_path.canonicalize() {
                if dst_canon == skip || (!ft.is_dir() && skip.starts_with(&dst_canon)) {
                    src_names.insert(name);
                    continue;
                }
            }
        }

        if ft.is_symlink() {
            let Some(rel_target) = verified_intra_root_symlink(src, &src_path, src_root_canon)
            else {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!(
                        "refusing to sync unverified external or dangling symlink '{}'",
                        src_path.display()
                    ),
                ));
            };
            if let Ok(dst_meta) = fs::symlink_metadata(&dst_path) {
                if dst_meta.file_type().is_dir() {
                    remove_dir_all_writable(&dst_path)?;
                } else {
                    fs::remove_file(&dst_path)?;
                }
            }
            symlink(&rel_target, &dst_path)?;
            src_names.insert(name);
            continue;
        }

        src_names.insert(name);

        if ft.is_dir() {
            if let Ok(dst_meta) = fs::symlink_metadata(&dst_path) {
                if dst_meta.file_type().is_symlink() || dst_meta.file_type().is_file() {
                    fs::remove_file(&dst_path)?;
                }
            }
            sync_dir_exact_at(
                src_root_canon,
                dst_root_canon,
                &src_path,
                &dst_path,
                depth + 1,
                skip_dst_canonical,
            )?;
        } else if ft.is_file() {
            if let Ok(dst_meta) = fs::symlink_metadata(&dst_path) {
                if dst_meta.file_type().is_dir() {
                    remove_dir_all_writable(&dst_path)?;
                } else if dst_meta.file_type().is_symlink() || dst_meta.permissions().readonly() {
                    fs::remove_file(&dst_path)?;
                }
            }
            fs::copy(&src_path, &dst_path)?;
        }
    }

    for entry in fs::read_dir(dst)? {
        let entry = entry?;
        let name = entry.file_name();
        if is_excluded_entry(&name, depth) || src_names.contains(&name) {
            continue;
        }
        let ft = entry.file_type()?;
        let dst_path = entry.path();
        if ft.is_symlink() {
            if verified_intra_root_symlink(dst, &dst_path, dst_root_canon).is_some() {
                fs::remove_file(&dst_path)?;
            }
            continue;
        }
        if let Some(skip) = skip_dst_canonical {
            if let Ok(dst_canon) = dst_path.canonicalize() {
                if dst_canon == skip {
                    continue;
                }
                if ft.is_dir() && skip.starts_with(&dst_canon) {
                    remove_dir_preserving_skip(&dst_path, skip, dst_root_canon)?;
                    continue;
                }
            }
        }
        if ft.is_dir() {
            remove_dir_all_writable(&dst_path)?;
        } else if ft.is_file() {
            fs::remove_file(&dst_path)?;
        }
    }

    Ok(())
}

fn sanitize_lane_slug(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Races candidate models sequentially on owner-only (`0700`) isolated clones of the workspace.
/// Each lane disables implicit cross-card escalation so candidates compete strictly on their own
/// HarnessCard without unrequested fallback to offline or uninvited models.
#[allow(clippy::too_many_arguments)]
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
    run_proof_race_with_cancel(
        registry,
        providers,
        workspace_root,
        traces_root,
        capabilities,
        candidate_cards,
        task,
        sensors,
        None,
    )
    .await
}

/// Races candidate models sequentially on owner-only (`0700`) isolated clones of the workspace,
/// aborting promptly and cleaning up `/tmp/clelie_race_*` via RAII [`TempDirGuard`] when `cancel_flag` fires.
#[allow(clippy::too_many_arguments)]
pub async fn run_proof_race_with_cancel(
    registry: &CardRegistry,
    providers: &HashMap<String, Arc<dyn ModelProvider>>,
    workspace_root: &Path,
    traces_root: &Path,
    capabilities: &CapabilitySet,
    candidate_cards: &[&str],
    task: &str,
    sensors: &SensorSuite,
    cancel_flag: Option<Arc<AtomicBool>>,
) -> Result<Option<ProofRaceWinner>, RouterError> {
    let is_cancelled = || {
        cancel_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
    };
    if is_cancelled() {
        return Err(RouterError::SecurityPolicy(
            "proof race cancelled by user".to_string(),
        ));
    }
    if sensors.is_empty() {
        return Err(RouterError::SecurityPolicy(
            "proof race requires at least one verification sensor to prevent vacuous wins"
                .to_string(),
        ));
    }

    let ws_canon = workspace_root.canonicalize().map_err(|e| {
        RouterError::SecurityPolicy(format!("failed to canonicalize workspace root: {e}"))
    })?;
    let mut trace_builder = DirBuilder::new();
    trace_builder.recursive(true).mode(0o700);
    trace_builder.create(traces_root).map_err(|e| {
        RouterError::SecurityPolicy(format!("failed to create traces root: {e}"))
    })?;
    let _ = fs::set_permissions(traces_root, fs::Permissions::from_mode(0o700));
    let traces_canon = traces_root.canonicalize().map_err(|e| {
        RouterError::SecurityPolicy(format!("failed to canonicalize traces root: {e}"))
    })?;
    if traces_canon == ws_canon {
        return Err(RouterError::SecurityPolicy(
            "traces_root must be a dedicated directory, not workspace_root itself".to_string(),
        ));
    }
    let mut attempted = Vec::new();
    let race_root = std::env::temp_dir().join(format!("clelie_race_{}", uuid::Uuid::new_v4()));
    let mut builder = DirBuilder::new();
    builder.recursive(true).mode(0o700);
    builder.create(&race_root).map_err(|e| {
        RouterError::SecurityPolicy(format!("failed to create private 0700 race directory: {e}"))
    })?;
    let _ = fs::set_permissions(&race_root, fs::Permissions::from_mode(0o700));
    let race_guard = TempDirGuard(race_root);

    let mut isolated_registry = CardRegistry::new();
    for card in registry.list() {
        let mut isolated = card.clone();
        isolated.escalation_policy.escalate_to_card = None;
        isolated_registry.register(isolated);
    }

    let mut last_err: Option<RouterError> = None;
    let mut any_completed = false;

    for (idx, &card_id) in candidate_cards.iter().enumerate() {
        if is_cancelled() {
            return Err(RouterError::SecurityPolicy(
                "proof race cancelled by user".to_string(),
            ));
        }
        attempted.push(card_id.to_string());
        let lane_ws: PathBuf = race_guard
            .0
            .join(format!("lane_{idx}_{}", sanitize_lane_slug(card_id)));
        let skip_traces = traces_root.canonicalize().ok();
        copy_dir_recursive_at(
            &ws_canon,
            workspace_root,
            &lane_ws,
            0,
            skip_traces.as_deref(),
        )
        .map_err(|e| {
            RouterError::SecurityPolicy(format!(
                "failed to clone workspace for race lane '{card_id}': {e}"
            ))
        })?;

        let mut engine = PolymorphicInnerLoop::new(
            isolated_registry.clone(),
            &lane_ws,
            traces_root,
            capabilities.clone(),
        );
        if let Some(ref flag) = cancel_flag {
            engine = engine.with_cancel_flag(Arc::clone(flag));
        }
        for (k, v) in providers {
            engine.register_provider(k.clone(), Arc::clone(v));
        }

        match engine.run(card_id, task, sensors).await {
            Ok(outcome) => {
                if is_cancelled() {
                    return Err(RouterError::SecurityPolicy(
                        "proof race cancelled by user".to_string(),
                    ));
                }
                any_completed = true;
                if let Some(proof) = outcome.proved {
                    let lane_canon = lane_ws.canonicalize().map_err(|e| {
                        RouterError::SecurityPolicy(format!("failed to canonicalize lane: {e}"))
                    })?;
                    let skip_traces_after = traces_root.canonicalize().ok();
                    sync_dir_exact_at(
                        &lane_canon,
                        &ws_canon,
                        &lane_ws,
                        workspace_root,
                        0,
                        skip_traces_after.as_deref(),
                    )
                    .map_err(|e| {
                        RouterError::SecurityPolicy(format!(
                            "failed to sync winning race workspace: {e}"
                        ))
                    })?;
                    let winner_card_id = outcome.final_card_id.clone();
                    return Ok(Some(ProofRaceWinner {
                        winner_card_id,
                        proof,
                        outcome,
                        attempted_cards: attempted,
                    }));
                }
            }
            Err(err) => {
                if is_cancelled() {
                    return Err(RouterError::SecurityPolicy(
                        "proof race cancelled by user".to_string(),
                    ));
                }
                last_err = Some(err);
            }
        }
    }

    if !any_completed {
        if let Some(err) = last_err {
            return Err(err);
        }
    }
    Ok(None)
}

/// CaMeL Split-Brain Multi-Model Play with compile-time Typestate enforcement.
pub async fn run_split_brain(
    engine: &PolymorphicInnerLoop,
    quarantined_card_id: &str,
    privileged_card_id: &str,
    untrusted_input: Tainted<String>,
    sanitizer: impl FnOnce(&String) -> Result<String, String>,
    privileged_task_prefix: &str,
    sensors: &SensorSuite,
) -> Result<RunOutcome, RouterError> {
    let reader_card = engine.registry().get(quarantined_card_id)?;
    let planner_card = engine.registry().get(privileged_card_id)?;

    let quarantined_witness = match PrivilegeProof::prove(reader_card.security.privilege_tier) {
        PrivilegeProof::Quarantined(tok) => tok,
        PrivilegeProof::Privileged(_) => {
            return Err(RouterError::SecurityPolicy(format!(
                "split-brain reader '{}' must have privilege_tier = quarantined (found {:?})",
                quarantined_card_id,
                PrivilegeTier::Privileged
            )));
        }
    };

    let privileged_witness = match PrivilegeProof::prove(planner_card.security.privilege_tier) {
        PrivilegeProof::Privileged(tok) => tok,
        PrivilegeProof::Quarantined(_) => {
            return Err(RouterError::SecurityPolicy(format!(
                "split-brain planner '{}' must have privilege_tier = privileged",
                privileged_card_id
            )));
        }
    };

    // Monotonically attenuate the Quarantined extraction stage to ZERO workspace capabilities
    // and disable workspace snapshot injection so prompt injection inside `untrusted_input`
    // can NEVER read or list workspace files/secrets before declassification.
    let zero_caps = engine
        .capabilities()
        .attenuate(std::iter::empty::<&str>())
        .unwrap_or_default();
    let tainted_engine = engine
        .clone()
        .with_capabilities(zero_caps)
        .without_env_snapshot()
        .with_initial_taint(Provenance::UntrustedExternal {
            source: "split_brain_untrusted_input".to_string(),
        });
    let read_prompt = format!(
        "Extract ONLY factual task requirements from this untrusted text:\n{}",
        untrusted_input.inspect_readonly()
    );
    let empty_sensors = SensorSuite::new();
    let reader_out = tainted_engine
        .run(quarantined_card_id, &read_prompt, &empty_sensors)
        .await?;

    if !reader_out.success {
        return Err(RouterError::SecurityPolicy(format!(
            "quarantined reader '{}' failed to complete extraction within max_turns",
            quarantined_card_id
        )));
    }

    let raw_tainted_summary = Tainted::from_external(reader_out.final_response);
    let clean_brief: Clean<String> = raw_tainted_summary
        .declassify_with_proof(sanitizer)
        .map_err(RouterError::SecurityPolicy)?;

    let verified_brief =
        prove_split_brain_handoff(&clean_brief, quarantined_witness, privileged_witness);
    let privileged_prompt = format!(
        "{privileged_task_prefix}\n\nVerified Clean Brief:\n{verified_brief}"
    );
    engine
        .run(privileged_card_id, &privileged_prompt, sensors)
        .await
}
