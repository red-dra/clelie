//! The owner host owns the jobs. No provider session, speaker or persona is
//! retained by a job. A job outlives a request, never the host.
use super::{https::Proxy, Cancel, Scratch};
use anyhow::{ensure, Context, Result};
use clelie_core::process::{run_bounded_process, truncate_utf8_bytes, ProcessFailure};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs,
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::task::JoinHandle;
use uuid::Uuid;

const FOREGROUND: Duration = Duration::from_secs(120);
const BACKGROUND: Duration = Duration::from_secs(6 * 3600);
const MAX_RUNNING: usize = 4;
const HISTORY: usize = 32;

#[derive(Clone)]
pub(super) struct Workspace {
    task: Option<u64>,
    work: PathBuf,
    shared: PathBuf,
}

fn private_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    let path = parent.join(name);
    if let Err(error) = fs::DirBuilder::new().mode(0o700).create(&path) {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(error.into());
        }
    }
    ensure!(
        path.symlink_metadata()?.is_dir() && path.canonicalize()? == path,
        "Expected a private crew directory"
    );
    Ok(path)
}

impl Workspace {
    pub fn open(dir: &Path, task: Option<u64>) -> Result<Self> {
        let base = private_dir(&dir.canonicalize()?, "crew-files")?;
        let scope = task.map_or_else(|| "chat".into(), |id| format!("task-{id}"));
        Ok(Self {
            task,
            work: private_dir(&base, &scope)?,
            shared: private_dir(&base, "shared")?,
        })
    }

    pub async fn run(
        &self,
        jobs: &Jobs,
        root: Arc<Scratch>,
        input: &str,
    ) -> Result<(bool, String)> {
        let command = input.trim();
        ensure!(
            !command.is_empty() && command.len() <= 32768 && !command.contains('\0'),
            "Invalid command"
        );
        if command == "@jobs" {
            return Ok((true, jobs.list(Some(self.task)).to_string()));
        }
        if let Some(id) = command.strip_prefix("@log ") {
            return jobs.result(self.task, id.trim().parse()?);
        }
        if let Some(id) = command.strip_prefix("@stop ") {
            jobs.stop(id.trim().parse()?, Some(self.task))?;
            return Ok((true, "Stopped job".into()));
        }
        if let Some(script) = command.strip_prefix("@start ") {
            ensure!(!script.trim().is_empty(), "Missing job script");
            let id = jobs.start(self.clone(), script.to_owned())?;
            return Ok((true, format!("Started {id} in $WORK. Use @log {id} for status and final output. Running is not a success verdict.")));
        }
        execute(self.clone(), root, command.to_owned(), false).await
    }
}

struct Job {
    id: Uuid,
    task: Option<u64>,
    started: Instant,
    handle: JoinHandle<()>,
    output: Arc<Mutex<Option<(bool, String)>>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

#[derive(Default)]
pub(in crate::explore) struct Jobs(Mutex<VecDeque<Job>>);

impl Jobs {
    fn start(&self, work: Workspace, script: String) -> Result<Uuid> {
        let mut jobs = self.0.lock().unwrap();
        ensure!(
            jobs.iter().filter(|j| !j.handle.is_finished()).count() < MAX_RUNNING,
            "Four jobs are running. Use @jobs to check progress."
        );
        if jobs.len() >= HISTORY {
            if let Some(index) = jobs.iter().position(|j| j.handle.is_finished()) {
                jobs.remove(index);
            }
        }
        let id = Uuid::new_v4();
        let task = work.task;
        let output = Arc::new(Mutex::new(None));
        let state = output.clone();
        // Never let a background writer race file tools in a request snapshot.
        let root = Scratch::create()?;
        let handle = tokio::spawn(async move {
            let result = execute(work, root, script, true)
                .await
                .unwrap_or_else(|_| (false, "Job unavailable or cancelled".into()));
            state.lock().unwrap().get_or_insert(result);
        });
        jobs.push_back(Job {
            id,
            task,
            started: Instant::now(),
            handle,
            output,
        });
        Ok(id)
    }

    fn result(&self, task: Option<u64>, id: Uuid) -> Result<(bool, String)> {
        let jobs = self.0.lock().unwrap();
        let job = jobs
            .iter()
            .find(|j| j.id == id && j.task == task)
            .context("Unknown job")?;
        let output = job.output.lock().unwrap().clone();
        Ok(output.unwrap_or_else(|| {
            (
                true,
                format!("Running for {} seconds", job.started.elapsed().as_secs()),
            )
        }))
    }

    pub(in crate::explore) fn list(&self, scope: Option<Option<u64>>) -> Value {
        Value::Array(
            self.0
                .lock()
                .unwrap()
                .iter()
                .rev()
                .filter(|j| scope.is_none_or(|task| task == j.task))
                .map(|j| {
                    let state = j.output.lock().unwrap();
                    let status = match state.as_ref() {
                        Some((true, _)) => "completed",
                        Some((false, s)) if s == "Cancelled" => "cancelled",
                        Some(_) => "failed",
                        None => "running",
                    };
                    json!({"id": j.id, "task": j.task, "status": status})
                })
                .collect(),
        )
    }

    pub(in crate::explore) fn stop(&self, id: Uuid, scope: Option<Option<u64>>) -> Result<()> {
        let jobs = self.0.lock().unwrap();
        let job = jobs
            .iter()
            .find(|j| j.id == id && scope.is_none_or(|task| task == j.task))
            .context("Unknown shell job")?;
        job.cancel();
        Ok(())
    }

    pub(in crate::explore) fn cancel(&self, task: Option<u64>) {
        for j in self.0.lock().unwrap().iter() {
            if task.is_none() || task == j.task {
                j.cancel();
            }
        }
    }
}

impl Job {
    fn cancel(&self) {
        let mut output = self.output.lock().unwrap();
        if output.is_none() {
            self.handle.abort();
            *output = Some((false, "Cancelled".into()));
        }
    }
}

const INIT: &str = r#"export HOME="$PWD" TMPDIR="$PWD" SRC="$PWD" WORK="$2" SHARED="$3"
export HTTPS_PROXY="$4" https_proxy="$4" NODE_USE_ENV_PROXY=1
export PATH="/opt/homebrew/bin:/Applications/Xcode.app/Contents/Developer/usr/bin:/Library/Developer/CommandLineTools/usr/bin:/usr/bin:/bin"
export LANG=en_US.UTF-8 GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_TERMINAL_PROMPT=0
export GIT_CEILING_DIRECTORIES="$PWD:$WORK:$SHARED" GIT_ALLOW_PROTOCOL=https:file
export SSL_CERT_FILE=/private/etc/ssl/cert.pem GIT_SSL_CAINFO=/private/etc/ssl/cert.pem CURL_CA_BUNDLE=/private/etc/ssl/cert.pem
export PIP_USE_DEPRECATED=legacy-certs PIP_CONFIG_FILE=/dev/null PIP_DISABLE_PIP_VERSION_CHECK=1 HF_HUB_DISABLE_XET=1
export HF_HOME="$WORK/.cache/huggingface" PIP_CACHE_DIR="$WORK/.cache/pip"
umask 077
ulimit -n 1024 || exit 125
if [ "$5" = job ]; then cd "$WORK" || exit 125; fi
exec /bin/sh -c "$1""#;

async fn execute(
    work: Workspace,
    root: Arc<Scratch>,
    script: String,
    background: bool,
) -> Result<(bool, String)> {
    ensure!(cfg!(target_os = "macos"), "Sandbox unavailable");
    let proxy = Proxy::open().await?;
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let _cancel = Cancel(stop.clone());
    tokio::task::spawn_blocking(move || {
        // Keep both the proxy and scratch directory alive until the process group exits.
        let params = [
            format!("ROOT={}", root.0.display()),
            format!("WORK={}", work.work.display()),
            format!("SHARED={}", work.shared.display()),
            format!("PORT={}", proxy.port),
        ];
        let result = run_bounded_process(
            "/usr/bin/sandbox-exec",
            &[
                "-D",
                &params[0],
                "-D",
                &params[1],
                "-D",
                &params[2],
                "-D",
                &params[3],
                "-p",
                include_str!("../crew.sb"),
                "/bin/sh",
                "-c",
                INIT,
                "crew",
                &script,
                work.work.to_str().context("Invalid crew path")?,
                work.shared.to_str().context("Invalid shared path")?,
                &proxy.url,
                if background { "job" } else { "foreground" },
            ],
            &root.0,
            if background { BACKGROUND } else { FOREGROUND },
            &[
                "PATH", "HOME", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR", "TZ", "TERM",
            ]
            .map(String::from),
            Some(&stop),
        );
        match result {
            Ok(out) => {
                let text = out
                    .combined_output()
                    .replace(&proxy.url, "[proxy]")
                    .replace(root.0.to_string_lossy().as_ref(), "$SRC")
                    .replace(work.work.to_string_lossy().as_ref(), "$WORK")
                    .replace(work.shared.to_string_lossy().as_ref(), "$SHARED");
                let status = out
                    .exit_code
                    .map_or_else(|| "signal".into(), |i| i.to_string());
                Ok((
                    out.success,
                    format!("Exit {status}\n{}", truncate_utf8_bytes(&text, 12000)),
                ))
            }
            Err(ProcessFailure::TimedOut(seconds)) => Ok((
                false,
                format!("Timed out after {seconds}s. For long work use @start in $WORK."),
            )),
            _ => Ok((false, "Command stopped or unavailable".into())),
        }
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn requests_reopen_only_their_work_and_explicitly_shared_artifacts() -> Result<()> {
        let root = Scratch::create()?;
        let a = Workspace::open(&root.0, Some(1))?;
        fs::write(a.work.join("result"), "saved")?;
        fs::write(a.shared.join("artifact"), "for everyone")?;
        let next = Workspace::open(&root.0, Some(1))?;
        assert_eq!(fs::read_to_string(next.work.join("result"))?, "saved");
        for task in [None, Some(2)] {
            let other = Workspace::open(&root.0, task)?;
            assert!(!other.work.join("result").exists());
            assert_eq!(
                fs::read_to_string(other.shared.join("artifact"))?,
                "for everyone"
            );
        }
        symlink(&root.0, root.0.join("crew-files/task-3"))?;
        assert!(Workspace::open(&root.0, Some(3)).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn jobs_are_scoped_and_stopping_the_worker_cancels_outstanding_work() {
        let jobs = Jobs::default();
        let id = Uuid::new_v4();
        jobs.0.lock().unwrap().push_back(Job {
            id,
            task: Some(1),
            started: Instant::now(),
            handle: tokio::spawn(std::future::pending()),
            output: Arc::default(),
        });
        assert!(jobs.result(None, id).is_err());
        assert!(jobs.stop(id, Some(Some(2))).is_err());
        assert_eq!(jobs.list(Some(None)), json!([]));
        jobs.cancel(Some(2));
        assert_eq!(jobs.list(None)[0]["status"], "running");
        jobs.cancel(None);
        assert_eq!(jobs.list(None)[0]["status"], "cancelled");
        assert!(!jobs.result(Some(1), id).unwrap().0);
    }
}
