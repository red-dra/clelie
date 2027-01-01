//! The owner host owns the jobs. No provider session, speaker or persona is
//! retained by a job. A job outlives a request, never the host.
use super::{https::Proxy, Scratch};
use anyhow::{ensure, Context, Result};
use clelie_core::process::{run_bounded_process, truncate_utf8_bytes, ProcessFailure};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::watch;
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
    // Cloned by contributor(), never inherited by a fresh request.
    external: Arc<AtomicBool>,
}

fn private_dir(parent: &Path, name: &str) -> Result<PathBuf> {
    let path = parent.join(name);
    if let Err(error) = fs::DirBuilder::new().mode(0o700).create(&path) {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(error.into());
        }
    }
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir() && meta.mode() & 0o077 == 0 && path.canonicalize()? == path,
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
            external: Arc::default(),
        })
    }

    // Parallel speakers need distinct repositories, virtual environments and
    // caches. Use a stable, path-safe key, independent of the chosen persona.
    pub(super) fn contributor(&self, model: &str) -> Result<Self> {
        let base = self.work.parent().context("Invalid workspace")?;
        let peers = private_dir(base, "contributors")?;
        let key = format!("{:x}", Sha256::digest(model.as_bytes()));
        let scope = self
            .work
            .file_name()
            .and_then(|s| s.to_str())
            .context("Missing scope")?;
        let work = private_dir(&private_dir(&peers, scope)?, &key)?;
        Ok(Self {
            work,
            ..self.clone()
        })
    }

    pub(super) fn external_activity(&self) -> bool {
        self.external.load(Ordering::Acquire)
    }

    pub async fn run(
        &self,
        jobs: &Jobs,
        root: Arc<Scratch>,
        input: &str,
        inspect: bool,
    ) -> Result<Output> {
        let inspect = inspect || self.external_activity();
        let command = input.trim();
        ensure!(
            !command.is_empty() && command.len() <= 32768 && !command.contains('\0'),
            "Invalid command"
        );
        let (background, script) = if command.starts_with('@') {
            let (verb, arg) = command
                .split_once(char::is_whitespace)
                .unwrap_or((command, ""));
            let arg = arg.trim();
            match verb {
                "@jobs" if arg.is_empty() => {
                    return Ok(Output::local(jobs.list(Some(&self.work)).to_string()))
                }
                "@log" => {
                    let mut output = jobs.result(&self.work, arg.parse()?)?;
                    output.external |= self.external_activity();
                    return Ok(output);
                }
                "@stop" if !inspect => {
                    jobs.stop(arg.parse()?, Some(&self.work)).await?;
                    return Ok(Output::local("Stopped job".into()));
                }
                "@start" if !arg.is_empty() && !inspect => (true, arg),
                _ => anyhow::bail!("Invalid or unavailable job directive"),
            }
        } else {
            (false, command)
        };
        ensure!(cfg!(target_os = "macos"), "Sandbox unavailable");
        let proxy = if inspect {
            None
        } else {
            let files = background.then(|| jobs.background_files(self.task));
            Some(Proxy::open(self.external.clone(), files).await?)
        };
        // Binding a listener yielded to other work. A contributor or job
        // may have connected while we were awaiting that bind.
        let proxy = if self.external_activity() {
            ensure!(
                !background,
                "This request now permits only offline inspection"
            );
            None
        } else {
            proxy
        };
        // A background writer must never race file tools in a source snapshot.
        let root = if background { Scratch::create()? } else { root };
        let script = script.to_owned();
        let work = self.clone();
        let (id, finished) = jobs.spawn(self, background, move |stop| {
            execute(work, root, script, background, proxy, stop)
        })?;
        if background {
            let mut output = Output::local(format!("Started {id} in $WORK. Use @log {id} for status and final output. Running is not a success verdict."));
            output.external = self.external_activity();
            return Ok(output);
        }
        let guard = Foreground { registry: jobs, id };
        // A concurrent admission may already have retired this completed
        // foreground entry. Its receiver still owns the exact outcome.
        let mut output = wait_for_exit(finished).await;
        drop(guard);
        // A local process may have read a file written by a background
        // transfer, including a job from an earlier pass of this task.
        output.external |= self.external_activity() || jobs.may_read_external_files(self.task);
        Ok(output)
    }
}

#[derive(Clone)]
pub(super) struct Output {
    pub ok: bool,
    pub text: String,
    pub external: bool,
}

impl Output {
    fn local(text: String) -> Self {
        Self {
            ok: true,
            text,
            external: false,
        }
    }
    fn failed(text: &str) -> Self {
        Self {
            ok: false,
            text: text.to_owned(),
            external: false,
        }
    }
}

// The worker publishes the outcome only after its process group and
// scratch cleanup have finished. Multiple callers can await the same exit.
type Completion = watch::Receiver<Option<Output>>;

async fn wait_for_exit(mut completion: Completion) -> Output {
    let _ = completion.wait_for(Option::is_some).await;
    let output = completion.borrow().clone();
    output.unwrap_or_else(|| Output::failed("Job unavailable"))
}

struct Job {
    id: Uuid,
    task: Option<u64>,
    scope: PathBuf,
    background: bool,
    started: Instant,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    completion: Completion,
}

impl Job {
    fn running(&self) -> bool {
        self.completion.borrow().is_none()
    }

    fn signal(&self) -> Completion {
        self.stop.store(true, Ordering::Release);
        self.completion.clone()
    }
}

struct Foreground<'a> {
    registry: &'a Jobs,
    id: Uuid,
}
impl Drop for Foreground<'_> {
    fn drop(&mut self) {
        let mut state = self.registry.0.lock().unwrap();
        state.jobs.retain(|j| {
            if j.id != self.id {
                return true;
            }
            // Dropping an interrupted request must not block the runtime.
            // Keep the runner visible to shutdown until teardown completes.
            j.signal();
            j.running()
        });
    }
}

#[derive(Default)]
struct Registry {
    closed: bool,
    jobs: VecDeque<Job>,
    // Independent of the bounded job history. Evicting a job record does
    // not erase a log file or make the task's filesystem trustworthy.
    networked_files: HashMap<Option<u64>, Arc<AtomicBool>>,
}

#[derive(Default)]
pub(in crate::explore) struct Jobs(Mutex<Registry>);

impl Jobs {
    fn background_files(&self, task: Option<u64>) -> Arc<AtomicBool> {
        self.0
            .lock()
            .unwrap()
            .networked_files
            .entry(task)
            .or_default()
            .clone()
    }

    fn may_read_external_files(&self, task: Option<u64>) -> bool {
        self.0
            .lock()
            .unwrap()
            .networked_files
            .get(&task)
            .is_some_and(|seen| seen.load(Ordering::Acquire))
    }

    fn spawn(
        &self,
        work: &Workspace,
        background: bool,
        run: impl FnOnce(Arc<AtomicBool>) -> Result<Output> + Send + 'static,
    ) -> Result<(Uuid, Completion)> {
        let mut registry = self.0.lock().unwrap();
        ensure!(!registry.closed, "World host is closing");
        let jobs = &mut registry.jobs;
        jobs.retain(|j| j.background || j.running());
        if background {
            ensure!(
                jobs.iter().filter(|j| j.background && j.running()).count() < MAX_RUNNING,
                "Four jobs are running. Use @jobs to check progress."
            );
            if jobs.iter().filter(|j| j.background).count() >= HISTORY {
                if let Some(i) = jobs.iter().position(|j| j.background && !j.running()) {
                    jobs.remove(i);
                }
            }
        }
        let id = Uuid::new_v4();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (done, finished) = watch::channel(None);
        let handle = thread::Builder::new()
            .name("crew-shell".into())
            .spawn(move || {
                let output = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(flag)))
                    .unwrap_or_else(|_| Ok(Output::failed("Job failed")))
                    .unwrap_or_else(|_| Output::failed("Job unavailable"));
                done.send_replace(Some(output));
            })?;
        jobs.push_back(Job {
            id,
            task: work.task,
            scope: work.work.clone(),
            background,
            started: Instant::now(),
            stop,
            thread: Some(handle),
            completion: finished.clone(),
        });
        Ok((id, finished))
    }

    fn result(&self, scope: &Path, id: Uuid) -> Result<Output> {
        let registry = self.0.lock().unwrap();
        let job = registry
            .jobs
            .iter()
            .find(|j| j.id == id && j.scope == scope)
            .context("Unknown job")?;
        let mut output = job.completion.borrow().clone().unwrap_or_else(|| {
            Output::local(format!(
                "Running for {} seconds",
                job.started.elapsed().as_secs()
            ))
        });
        output.external |= job.background
            && registry
                .networked_files
                .get(&job.task)
                .is_some_and(|seen| seen.load(Ordering::Acquire));
        Ok(output)
    }

    pub(in crate::explore) fn list(&self, scope: Option<&Path>) -> Value {
        let registry = self.0.lock().unwrap();
        Value::Array(
            registry
                .jobs
                .iter()
                .filter(|j| j.background && scope.is_none_or(|dir| dir == j.scope))
                .rev()
                .map(|j| {
                    let status = match j.completion.borrow().as_ref() {
                        None => "running",
                        Some(out) if out.ok => "completed",
                        Some(out) if out.text == "Cancelled" => "cancelled",
                        Some(_) => "failed",
                    };
                    json!({"id":j.id,"task":j.task,"status":status})
                })
                .collect(),
        )
    }

    pub(in crate::explore) async fn stop(&self, id: Uuid, scope: Option<&Path>) -> Result<()> {
        let completion = {
            let state = self.0.lock().unwrap();
            state
                .jobs
                .iter()
                .find(|j| j.background && j.id == id && scope.is_none_or(|dir| dir == j.scope))
                .context("Unknown shell job")?
                .signal()
        };
        wait_for_exit(completion).await;
        Ok(())
    }

    pub(in crate::explore) fn busy(&self) -> bool {
        self.0
            .try_lock()
            .map(|state| state.jobs.iter().any(Job::running))
            .unwrap_or(true)
    }

    // Hold the same admission lock through exec, including the gap after
    // the TUI idle check. Failed exec releases it for the original host.
    pub(in crate::explore) fn while_idle(&self, f: impl FnOnce() -> Result<()>) -> Result<()> {
        let state = self.0.lock().unwrap();
        ensure!(
            !state.jobs.iter().any(Job::running),
            "Wait for crew jobs to finish or stop them in Tasks."
        );
        f()
    }

    pub(in crate::explore) fn close_if_idle(&self) -> Result<()> {
        let mut state = self.0.lock().unwrap();
        ensure!(
            !state.jobs.iter().any(Job::running),
            "Wait for crew jobs to finish or stop them in Tasks."
        );
        state.closed = true;
        Ok(())
    }

    pub(in crate::explore) async fn cancel(&self, task: Option<u64>) {
        let completions: Vec<_> = self
            .0
            .lock()
            .unwrap()
            .jobs
            .iter()
            .filter(|j| j.background && (task.is_none() || task == j.task))
            .map(Job::signal)
            .collect();
        for completion in completions {
            wait_for_exit(completion).await;
        }
    }

    pub(in crate::explore) fn shutdown(&self) {
        // Host teardown is the only synchronous join path. Close admission
        // first, then release the registry before waiting for the OS threads.
        let threads: Vec<_> = {
            let mut state = self.0.lock().unwrap();
            state.closed = true;
            state
                .jobs
                .iter_mut()
                .filter_map(|job| {
                    job.signal();
                    job.thread.take()
                })
                .collect()
        };
        for thread in threads {
            let _ = thread.join();
        }
    }
}

impl Drop for Jobs {
    fn drop(&mut self) {
        self.shutdown();
    }
}

const INIT: &str = r#"export HOME="$PWD" TMPDIR="$PWD" SRC="$PWD" WORK="$2" SHARED="$3"
if [ -n "$4" ]; then export HTTPS_PROXY="$4" https_proxy="$4" NODE_USE_ENV_PROXY=1; fi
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

fn execute(
    work: Workspace,
    root: Arc<Scratch>,
    script: String,
    background: bool,
    proxy: Option<Proxy>,
    stop: Arc<AtomicBool>,
) -> Result<Output> {
    let url = proxy.as_ref().map_or("", |p| p.url.as_str());
    let params = [
        format!("ROOT={}", root.0.display()),
        format!("WORK={}", work.work.display()),
        format!("SHARED={}", work.shared.display()),
        format!("PORT={}", proxy.as_ref().map_or(0, |p| p.port)),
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
            url,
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
    let external = proxy.as_ref().is_some_and(Proxy::used);
    let (ok, text) = match result {
        Ok(out) => {
            let mut text = out.combined_output();
            if !url.is_empty() {
                text = text.replace(url, "[proxy]");
            }
            let text = text
                .replace(root.0.to_string_lossy().as_ref(), "$SRC")
                .replace(work.work.to_string_lossy().as_ref(), "$WORK")
                .replace(work.shared.to_string_lossy().as_ref(), "$SHARED");
            let status = out
                .exit_code
                .map_or_else(|| "signal".into(), |i| i.to_string());
            (
                out.success,
                format!("Exit {status}\n{}", truncate_utf8_bytes(&text, 12000)),
            )
        }
        Err(ProcessFailure::Cancelled) => (false, "Cancelled".into()),
        Err(ProcessFailure::TimedOut(seconds)) => (
            false,
            format!("Timed out after {seconds}s. For long work use @start in $WORK."),
        ),
        _ => (false, "Command stopped or unavailable".into()),
    };
    Ok(Output { ok, text, external })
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

    #[test]
    fn peers_isolate_work_and_reject_widened_directories() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let root = Scratch::create()?;
        let work = Workspace::open(&root.0, Some(5))?;
        let a = work.contributor("a/../b")?;
        let b = work.contributor("b")?;
        assert_ne!(work.work, a.work);
        assert_ne!(a.work, b.work);
        assert_eq!(work.shared, b.shared);
        assert_eq!(work.contributor("b")?.work, b.work);
        for scope in [&work, &a, &b] {
            fs::create_dir(scope.work.join("venv"))?;
        }
        for path in [&work.work, &work.shared, &root.0.join("crew-files")] {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
            assert!(Workspace::open(&root.0, Some(5)).is_err());
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    #[tokio::test(flavor = "current_thread")]
    async fn cancelling_does_not_block_the_runtime_or_the_registry() -> Result<()> {
        let root = Scratch::create()?;
        let work = Workspace::open(&root.0, Some(1))?;
        let jobs = Jobs::default();
        for all in [false, true] {
            let (release, cleanup) = std::sync::mpsc::channel();
            let (id, _) = jobs.spawn(&work, true, move |stop| {
                while !stop.load(Ordering::Acquire) {
                    thread::yield_now();
                }
                cleanup.recv_timeout(Duration::from_secs(3))?;
                Ok(Output::failed("Cancelled"))
            })?;
            let cancel = async {
                if all {
                    jobs.cancel(None).await;
                    Ok(())
                } else {
                    jobs.stop(id, None).await
                }
            };
            let poll = async {
                // On this single-threaded executor a blocking stop or a held
                // registry lock would starve this poll until the timeout.
                assert_eq!(jobs.list(None)[0]["status"], "running");
                assert!(jobs.busy());
                release.send(()).unwrap();
            };
            let (result, ()) = tokio::join!(biased; cancel, poll);
            result?;
            assert_eq!(jobs.list(None)[0]["status"], "cancelled");
        }
        Ok(())
    }

    #[tokio::test]
    async fn request_and_background_activity_remain_visible_during_cleanup() -> Result<()> {
        let jobs = Jobs::default();
        let root = Scratch::create()?;
        let work = Workspace::open(&root.0, Some(1))?;
        let peer = work.contributor("other")?;
        let (id, _) = jobs.spawn(&peer, true, |stop| {
            while !stop.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(1));
            }
            Ok(Output::failed("Cancelled"))
        })?;
        assert!(!jobs.result(&peer.work, id)?.external);
        peer.external.store(true, Ordering::Release);
        jobs.background_files(peer.task)
            .store(true, Ordering::Release);
        assert!(work.external_activity());
        assert!(jobs.result(&peer.work, id)?.external);
        assert!(work
            .run(&jobs, root.clone(), "@start echo no", false)
            .await
            .is_err());
        jobs.cancel(None).await;
        assert!(jobs.result(&peer.work, id)?.external);
        assert!(jobs.may_read_external_files(Some(1)));
        assert!(!jobs.may_read_external_files(Some(2)));
        assert!(!Workspace::open(&root.0, Some(2))?.external_activity());
        Ok(())
    }

    #[tokio::test]
    async fn cancellation_returns_only_after_cleanup_and_releases_exactly_one_slot() -> Result<()> {
        let jobs = Jobs::default();
        let root = Scratch::create()?;
        let work = Workspace::open(&root.0, Some(1))?;
        let peer = work.contributor("other")?;
        let cleaned = Arc::new(std::sync::atomic::AtomicUsize::default());
        let start = || {
            let cleaned = cleaned.clone();
            jobs.spawn(&work, true, move |stop| {
                while !stop.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(1));
                }
                thread::sleep(Duration::from_millis(20));
                cleaned.fetch_add(1, Ordering::Release);
                Ok(Output::failed("Cancelled"))
            })
        };
        let (id, _) = start()?;
        for _ in 1..MAX_RUNNING {
            start()?;
        }
        assert!(start().is_err());
        assert!(jobs.stop(id, Some(&peer.work)).await.is_err());
        assert!(jobs.result(&peer.work, id).is_err());
        assert_eq!(jobs.list(Some(&peer.work)), json!([]));
        jobs.cancel(Some(2)).await;
        assert!(jobs.busy());
        jobs.stop(id, Some(&work.work)).await?;
        assert_eq!(cleaned.load(Ordering::Acquire), 1);
        assert_eq!(jobs.result(&work.work, id)?.text, "Cancelled");
        start()?;
        assert!(start().is_err());
        jobs.cancel(None).await;
        assert!(!jobs.busy());
        assert_eq!(cleaned.load(Ordering::Acquire), MAX_RUNNING + 1);
        Ok(())
    }

    #[tokio::test]
    async fn host_blocks_restart_and_synchronously_reaps_its_child_on_drop() -> Result<()> {
        use crate::explore::{Host, ServerOptions};
        let root = Scratch::create()?;
        let host = Host::bind(
            root.0.clone(),
            root.0.join("traces"),
            Default::default(),
            vec![],
            &ServerOptions::default(),
        )
        .await?;
        let jobs = host.jobs.clone();
        let work = Workspace::open(&root.0, None)?;
        let dir = work.work.clone();
        let (id, _) = jobs.spawn(&work, true, move |stop| {
            let status = run_bounded_process(
                "/bin/sh",
                &["-c", "echo $$ > child.pid && exec sleep 30"],
                &dir,
                Duration::from_secs(35),
                &[],
                Some(&stop),
            );
            assert!(matches!(status, Err(ProcessFailure::Cancelled)));
            Ok(Output::failed("Cancelled"))
        })?;
        for _ in 0..200 {
            if fs::read_to_string(work.work.join("child.pid")).is_ok_and(|s| !s.is_empty()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let pid = fs::read_to_string(work.work.join("child.pid"))?;
        assert!(host.busy());
        assert!(host.while_shell_idle(|| panic!("must not exec")).is_err());
        assert!(jobs.close_if_idle().is_err());
        drop(host);
        assert_eq!(jobs.result(&work.work, id)?.text, "Cancelled");
        assert!(!std::process::Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .output()?
            .status
            .success());
        assert!(jobs.spawn(&work, true, |_| panic!("host closed")).is_err());
        Ok(())
    }

    #[tokio::test]
    async fn log_retains_external_origin_and_job_directives_do_not_fall_through() -> Result<()> {
        let root = Scratch::create()?;
        let jobs = Jobs::default();
        let work = Workspace::open(&root.0, None)?;
        let (id, done) = jobs.spawn(&work, true, |_| {
            Ok(Output {
                ok: false,
                text: "remote".into(),
                external: true,
            })
        })?;
        wait_for_exit(done).await;
        while jobs.busy() {
            tokio::task::yield_now().await;
        }
        let log = work
            .run(&jobs, root.clone(), &format!("@log\t{id}"), true)
            .await?;
        assert!(log.external && !log.ok);
        for bad in ["@start", "@jobs extra", "@stop", "@unknown\ntouch sentinel"] {
            assert!(work.run(&jobs, root.clone(), bad, false).await.is_err());
        }
        assert!(work
            .run(&jobs, root.clone(), "@start\ntouch sentinel", true)
            .await
            .is_err());
        assert!(work
            .run(&jobs, root.clone(), &format!("@stop {id}"), true)
            .await
            .is_err());
        assert!(!root.0.join("sentinel").exists());
        Ok(())
    }
}
