//! Owner-only, plain-text handoffs. The journal controls scheduling and
//! publication. A file can inform a model but can never authorize a write.
use super::*;
use serde_json::{json, Value};

const BRIEF_LIMIT: usize = 6000;
const FILE_LIMIT: u64 = 256 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Brief {
    pub text: String,
    pub author: String,
    pub peers: Vec<String>,
    pub approved: bool,
    pub reuse: bool,
    pub draft: u64,
    pub pass: u64,
}

impl Task {
    pub(super) fn apply_brief(&mut self, next: &Option<Brief>, revision: u64) -> Result<()> {
        ensure!(
            self.guided
                && !self.archived
                && !self.paused
                && !matches!(self.status(), "done" | "open"),
            "This task cannot accept a brief"
        );
        match (&self.brief, next) {
            (None, Some(b)) => {
                ensure!(
                    !b.approved && !b.reuse && b.draft == revision && b.pass == self.passes + 1,
                    "Invalid draft"
                );
                ensure!(
                    std::iter::once(&b.author)
                        .chain(&b.peers)
                        .all(|s| !s.is_empty() && s.len() <= 512 && !s.contains(char::is_control)),
                    "Invalid author"
                );
            }
            (Some(old), Some(b)) => {
                ensure!(
                    b.approved
                        && b.pass == self.passes + 1
                        && old.author == b.author
                        && old.peers == b.peers
                        && b.draft == old.draft
                        && (!b.reuse || self.mode == Mode::Permanent),
                    "Invalid approval"
                );
            }
            (Some(_), None) => (),
            _ => anyhow::bail!("No brief to replace"),
        }
        if let Some(b) = next {
            validate_brief(&b.text)?;
        }
        self.brief.clone_from(next);
        self.revision = revision;
        Ok(())
    }
}

fn validate_brief(text: &str) -> Result<()> {
    ensure!(
        !text.trim().is_empty()
            && text.len() <= BRIEF_LIMIT
            && !text
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r')),
        "Brief must be 1–6000 bytes of plain text."
    );
    Ok(())
}

fn output(dir: &Path, task: u64, pass: u64, stage: &str, create: bool) -> Result<PathBuf> {
    let mut path = dir.to_owned();
    for name in [
        "workspaces",
        &format!("task-{task}"),
        &format!("pass-{pass}"),
        stage,
        "output",
    ] {
        path.push(name);
        if create {
            secure_dir(&path)?;
        } else {
            let meta = fs::symlink_metadata(&path)?;
            ensure!(
                meta.is_dir() && meta.mode() & 0o077 == 0,
                "Invalid workspace folder"
            );
        }
    }
    Ok(path)
}

pub(super) fn write(folder: &Path, name: &str, text: &str) -> Result<()> {
    ensure!(text.len() as u64 <= FILE_LIMIT, "Workspace file too large");
    let temp = folder.join(uuid::Uuid::new_v4().to_string());
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temp)?;
    file.write_all(text.as_bytes())?;
    file.sync_data()?;
    fs::rename(temp, folder.join(name))?;
    Ok(())
}

pub(super) fn read(folder: &Path, name: &str) -> Result<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(folder.join(name))?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.nlink() == 1 && meta.mode() & 0o077 == 0,
        "Invalid workspace file"
    );
    let mut text = String::new();
    file.take(FILE_LIMIT + 1).read_to_string(&mut text)?;
    ensure!(text.len() as u64 <= FILE_LIMIT, "Workspace file too large");
    Ok(text)
}

pub(super) fn propose(
    dir: &Path,
    journal: &mut Journal,
    task: u64,
    author: String,
    peers: Vec<String>,
    text: String,
) -> Result<u64> {
    validate_brief(&text)?;
    let draft = journal.state.events.len() as u64;
    let pass = journal.state.tasks[&task].passes + 1;
    let folder = output(dir, task, pass, "01-brief", true)?;
    write(&folder, &format!("draft-{draft}.md"), &text)?;
    let brief = Brief {
        pass,
        author,
        peers,
        text,
        approved: false,
        reuse: false,
        draft,
    };
    journal.append(Event::TaskBrief {
        task,
        brief: Some(brief),
    })
}

// Read the editable copy at inspection time. Never load it into a model
// until a human confirms that exact version through the private board.
pub fn draft(dir: &Path, task: u64, revision: u64) -> Result<Value> {
    let state = read_only(dir)?;
    let item = state.tasks.get(&task).context("Unknown task")?;
    ensure!(
        item.status() == "review" && revision == item.revision,
        "Brief changed. Reopen it."
    );
    let brief = item.brief.as_ref().context("No brief")?;
    let pass = item.passes + 1;
    let name = format!("draft-{}.md", brief.draft);
    let folder = output(dir, task, pass, "01-brief", false)?;
    let text =
        read(&folder, &name).context("Check the private draft file or request a new brief.")?;
    validate_brief(&text)?;
    Ok(
        json!({"text":text, "path":format!("workspaces/task-{task}/pass-{pass}/01-brief/output/{name}")}),
    )
}

pub fn decide(
    dir: &Path,
    task: u64,
    revision: u64,
    original: Option<String>,
    text: Option<String>,
    reuse: bool,
) -> Result<()> {
    let mut journal = Journal::open(dir)?;
    let item = journal.state.tasks.get(&task).context("Unknown task")?;
    ensure!(item.revision == revision, "Task changed. Reopen the brief.");
    ensure!(
        !board::other_worker(dir)?.is_some_and(|owner| owner.active == Some(task)),
        "Wait for this task to stop before revising its brief."
    );
    let mut brief = item.brief.clone().context("No brief to review")?;
    let next = if let Some(text) = text {
        ensure!(
            matches!(item.status(), "review" | "queued" | "permanent"),
            "Brief unavailable."
        );
        ensure!(
            !reuse || item.mode == Mode::Permanent,
            "Only permanent tasks can reuse a brief."
        );
        let pass = item.passes + 1;
        let folder = output(dir, task, pass, "01-brief", true)?;
        let disk = if brief.approved {
            brief.text.clone()
        } else {
            read(&folder, &format!("draft-{}.md", brief.draft))?
        };
        ensure!(
            original.as_deref() == Some(&disk),
            "Draft changed on disk. Reopen it before approving."
        );
        brief.text = text.trim().to_owned();
        validate_brief(&brief.text)?;
        brief.pass = pass;
        brief.approved = true;
        brief.reuse = reuse;
        write(&folder, "approved.md", &brief.text)?;
        Some(brief)
    } else {
        None
    };
    journal.append(Event::TaskBrief { task, brief: next })?;
    Ok(())
}

pub(super) fn approved(dir: &Path, task: u64, brief: &Brief) -> Result<String> {
    let folder = output(dir, task, brief.pass, "01-brief", false)?;
    let text = read(&folder, "approved.md").context("Reopen the brief and save it again.")?;
    ensure!(
        brief.approved && text == brief.text,
        "Approved brief changed on disk. Review and save it again before running."
    );
    Ok(text)
}

#[derive(Default, Deserialize)]
pub struct Artifacts {
    pub research: Option<Value>,
    pub edits: Option<Value>,
    pub reviews: Option<Value>,
}

const STAGES: [(&str, &str); 5] = [
    ("01-brief", "approved.md"),
    ("02-research", "sources.json"),
    ("03-edit", "edits.json"),
    ("04-review", "reviews.json"),
    ("05-delivery", "result.md"),
];

impl Artifacts {
    pub(super) fn save(
        &self,
        dir: &Path,
        task: u64,
        pass: u64,
        brief: Option<&Brief>,
        text: &str,
    ) -> Result<()> {
        let store = |index: usize, text: &str| -> Result<()> {
            let (stage, name) = STAGES[index];
            write(&output(dir, task, pass, stage, true)?, name, text)
        };
        store(4, text)?;
        if let Some(b) = brief {
            store(0, &b.text)?;
        }
        for (index, data) in [&self.research, &self.edits, &self.reviews]
            .into_iter()
            .enumerate()
        {
            if let Some(data) = data {
                store(index + 1, &serde_json::to_string_pretty(data)?)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Receipt {
    pub pull: u64,
    pub commit: String,
}

// The worker publishes the immutable journal reply, never an editable file.
#[derive(Clone, Debug, Serialize)]
pub struct Delivery {
    pub(super) reply: u64,
    pub(super) pull: Option<u64>,
    pub(super) commit: Option<String>,
}

// Older library answers carried a blank publication warning. Omit that
// status from the document while keeping the original journal intact.
pub(super) fn document(text: &str) -> &str {
    text.strip_suffix("\n\n**No PR submitted.**")
        .unwrap_or(text)
}

impl State {
    fn delivery(&self, task: u64, pass: u64) -> Result<(&Delivery, &str)> {
        let item = self.tasks.get(&task).context("Unknown task")?;
        ensure!(
            item.mode != Mode::Local && (1..=item.passes).contains(&pass),
            "Unknown task pass"
        );
        let delivery = &item.deliveries[(pass - 1) as usize];
        let Event::ModelReply { text, .. } = &self.events[delivery.reply as usize] else {
            anyhow::bail!("Missing delivery")
        };
        Ok((delivery, document(text)))
    }

    pub(super) fn apply_report(&mut self, task: u64, pass: u64, receipt: &Receipt) -> Result<()> {
        ensure!(
            receipt.pull > 0
                && receipt.commit.len() == 40
                && receipt.commit.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid GitHub receipt"
        );
        ensure!(
            self.delivery(task, pass)?.0.pull.is_none(),
            "Already published"
        );
        let item = self.tasks.get_mut(&task).context("Unknown task")?;
        let delivery = &mut item.deliveries[(pass - 1) as usize];
        delivery.pull = Some(receipt.pull);
        delivery.commit = Some(receipt.commit.clone());
        if !item.pulls.contains(&receipt.pull) {
            item.pulls.push(receipt.pull);
        }
        Ok(())
    }
}

pub fn report(dir: &Path, task: u64, pass: u64, reply: u64) -> Result<String> {
    let state = read_only(dir)?;
    let (delivery, text) = state.delivery(task, pass)?;
    ensure!(
        state.tasks[&task].revision == reply && delivery.reply == reply,
        "Task changed before report publication."
    );
    ensure!(
        delivery.pull.is_none(),
        "Already published. Reopen the pass for the link."
    );
    // Keep a failed pass and its explanation visible locally. Stripping a
    // diagnostic here would turn an answer into a publishable document.
    ensure!(
        !text
            .lines()
            .any(|line| line.trim_start().starts_with("**No PR submitted.**")),
        "An answer with a publication warning cannot become a report."
    );
    Ok(text.to_owned())
}

pub fn record_report(dir: &Path, task: u64, pass: u64, text: &str, receipt: Receipt) -> Result<()> {
    let mut journal = Journal::open(dir)?;
    let (original, saved) = journal.state.delivery(task, pass)?;
    ensure!(saved == text, "Delivery changed. Check GitHub.");
    if original.pull == Some(receipt.pull) && original.commit.as_ref() == Some(&receipt.commit) {
        return Ok(());
    }
    journal.append(Event::ReportPublished {
        task,
        pass,
        receipt,
    })?;
    Ok(())
}

pub fn files(dir: &Path, task: u64, pass: u64) -> Result<Value> {
    let state = read_only(dir)?;
    let (delivery, text) = state.delivery(task, pass)?;
    ensure!(!state.tasks[&task].archived, "Archived task");
    let mut files = Vec::new();
    for (stage, name) in STAGES {
        if stage == "05-delivery" {
            files.push(json!({"stage":stage,"name":name,"text":text}));
            continue;
        }
        let result = output(dir, task, pass, stage, false).and_then(|folder| read(&folder, name));
        match result {
            Ok(text) => files.push(json!({"stage":stage,"name":name,"text":text})),
            Err(e)
                if e.downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::NotFound) =>
            {
                ()
            }
            Err(e) => return Err(e),
        }
    }
    Ok(
        json!({"files":files,"path":format!("workspaces/task-{task}/pass-{pass}"),
        "delivery":delivery}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use board::{add, add_task, claim, control, list, Control};
    use std::os::unix::fs::symlink;

    fn pending(mode: Mode) -> Result<PathBuf> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        add_task(&dir, "Improve the garden".into(), mode, true)?;
        let pass = claim(&dir, true)?.unwrap();
        assert!(pass.planning);
        pass.question
            .publish(&dir, "a".into(), vec!["b".into()], "Original brief")?;
        Ok(dir)
    }

    #[test]
    fn review_survives_restart_and_yields_to_unrelated_work() -> Result<()> {
        let dir = pending(Mode::Once)?;
        let item = &list(&dir)?[0];
        assert_eq!(item.status, "review");
        assert_eq!(item.passes, 0);
        assert!(item.result.is_none() && claim(&dir, true)?.is_none());
        assert!(question(&dir, Some(0))?
            .publish(&dir, "other".into(), vec![], "bypass")
            .is_err());
        add(&dir, "Second task".into(), Mode::Once)?;
        assert_eq!(claim(&dir, true)?.unwrap().id, 2);
        control(&dir, 1, Control::Pause)?;
        control(&dir, 1, Control::Resume)?;
        assert!(decide(&dir, 1, item.revision, None, None, false).is_err());
        let rev = list(&dir)?[0].revision;
        decide(
            &dir,
            1,
            rev,
            Some("Original brief".into()),
            Some("Keep the trees".into()),
            false,
        )?;
        assert!(decide(&dir, 1, rev, None, None, false).is_err());
        let pass = claim(&dir, true)?.unwrap();
        assert_eq!(pass.id, 1);
        assert!(!pass.planning);
        assert_eq!(pass.brief.as_deref(), Some("Keep the trees"));
        pass.question
            .publish(&dir, "b".into(), vec![], "Finished")?;
        assert_eq!(list(&dir)?[0].status, "done");
        assert_eq!(files(&dir, 1, 1)?["files"][0]["text"], "Keep the trees");
        assert!(files(&dir, 1, 2).is_err());
        control(&dir, 1, Control::Archive)?;
        assert!(files(&dir, 1, 1).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn publication_rechecks_the_active_delivery_and_ignores_disk_edits() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        add(&dir, "Recurring report".into(), Mode::Permanent)?;
        let reply = claim(&dir, true)?.unwrap().question.publish(
            &dir,
            "author".into(),
            vec!["reviewer".into()],
            "# Reviewed",
        )?;
        let file = output(&dir, 1, 1, "05-delivery", false)?.join("result.md");
        fs::write(file, "Unreviewed edit")?;
        assert_eq!(report(&dir, 1, 1, reply)?, "# Reviewed");
        control(&dir, 1, Control::Pause)?;
        control(&dir, 1, Control::Resume)?;
        assert!(report(&dir, 1, 1, reply).is_err());
        assert!(list(&dir)?[0].pulls.is_empty());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn failed_answer_stays_local_with_its_diagnostic() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        add(&dir, "Report".into(), Mode::Once)?;
        let answer = "# Draft\n\nIncomplete.\n\n**No PR submitted.** No valid task plan.";
        let reply =
            claim(&dir, true)?
                .unwrap()
                .question
                .publish(&dir, "writer".into(), vec![], answer)?;
        assert!(report(&dir, 1, 1, reply).is_err());
        assert_eq!(files(&dir, 1, 1)?["files"][0]["text"], answer);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn report_uses_the_reviewed_pass_and_preserves_task_progress() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        add(&dir, "Report".into(), Mode::Permanent)?;
        let first = claim(&dir, true)?.unwrap().question.publish(
            &dir,
            "a".into(),
            vec!["coauthor".into(), "reviewer".into()],
            "# Findings\n\n**No PR submitted.**",
        )?;
        assert_eq!(report(&dir, 1, 1, first)?, "# Findings");
        let second = claim(&dir, true)?.unwrap().question.with_pull(12).publish(
            &dir,
            "b".into(),
            vec![],
            "Game PR",
        )?;
        let file = output(&dir, 1, 1, "05-delivery", false)?.join("result.md");
        fs::write(file, "Do not publish this edit")?;
        assert_eq!(files(&dir, 1, 1)?["files"][0]["text"], "# Findings");
        assert!(report(&dir, 1, 1, first).is_err());
        assert!(report(&dir, 1, 1, second).is_err());
        assert!(report(&dir, 1, 2, second).is_err());
        assert!(report(&dir, 1, 0, first).is_err());
        let receipt = Receipt {
            pull: 31,
            commit: "a".repeat(40),
        };
        assert!(record_report(&dir, 1, 1, "Changed", receipt.clone()).is_err());
        for _ in 0..2 {
            record_report(&dir, 1, 1, "# Findings", receipt.clone())?;
        }
        assert!(report(&dir, 1, 1, first).is_err());
        let item = &list(&dir)?[0];
        assert_eq!(item.passes, 2);
        assert_eq!(item.revision, second);
        assert_eq!(item.result.as_deref(), Some("Game PR"));
        assert_eq!(item.pulls, [12, 31]);
        let credits = board::contributions(&dir)?;
        assert_eq!(credits[&31].authors, ["a", "coauthor"]);
        assert_eq!(credits[&31].reviewers, ["reviewer"]);
        assert_eq!(files(&dir, 1, 1)?["delivery"]["commit"], receipt.commit);
        assert_eq!(files(&dir, 1, 2)?["delivery"]["pull"], 12);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn standing_direction_is_explicit_and_may_be_revised_without_another_plan() -> Result<()> {
        for reuse in [false, true] {
            let dir = pending(Mode::Permanent)?;
            let revision = list(&dir)?[0].revision;
            decide(
                &dir,
                1,
                revision,
                Some("Original brief".into()),
                Some("Use dawn".into()),
                reuse,
            )?;
            {
                let pass = claim(&dir, true)?.unwrap();
                pass.question
                    .publish(&dir, "b".into(), vec![], "Pass one")?;
            }
            assert_eq!(claim(&dir, true)?.unwrap().planning, !reuse);
            if reuse {
                let next = list(&dir)?[0].revision;
                decide(
                    &dir,
                    1,
                    next,
                    Some("Use dawn".into()),
                    Some("Use dusk".into()),
                    true,
                )?;
                assert_eq!(
                    claim(&dir, true)?.unwrap().brief.as_deref(),
                    Some("Use dusk")
                );
                assert_eq!(files(&dir, 1, 1)?["files"][0]["text"], "Use dawn");
            }
            fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    #[test]
    fn disk_edits_require_review_and_symlinks_are_rejected() -> Result<()> {
        let dir = pending(Mode::Once)?;
        let rev = list(&dir)?[0].revision;
        let path = dir.join(draft(&dir, 1, rev)?["path"].as_str().unwrap());
        fs::write(&path, "Edited")?;
        assert!(decide(
            &dir,
            1,
            rev,
            Some("Original brief".into()),
            Some("Approved".into()),
            false
        )
        .is_err());
        decide(
            &dir,
            1,
            rev,
            Some("Edited".into()),
            Some("Approved".into()),
            false,
        )?;
        let approved = path.with_file_name("approved.md");
        fs::write(&approved, "Unapproved")?;
        assert!(claim(&dir, true).is_err());
        fs::remove_file(&approved)?;
        symlink(&path, &approved)?;
        assert!(claim(&dir, true).is_err());
        decide(&dir, 1, list(&dir)?[0].revision, None, None, false)?;
        assert!(claim(&dir, true)?.unwrap().planning);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
