//! Single canonical bounded subprocess runner & UTF-8 boundary helpers.
//!
//! Shared across [`clelie-projectors`] and [`clelie-sensors`] so child process-group
//! isolation (`process_group(0)`), secret API-key scrubbing, non-blocking 2 MiB pipe
//! draining, cooperative cancellation, and `-pgid` `SIGKILL` reaping exist in one place.

use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant};

pub const HOST_SHELL: &str = "/bin/sh";

const CHILD_ENV: &[&str] = &[
    "PATH", "HOME", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR", "TZ", "TERM",
];

const PROCESS_POLL_INTERVAL: Duration = Duration::from_millis(15);
const PIPE_DRAIN_TIMEOUT: Duration = Duration::from_millis(200);
pub const MAX_CAPTURE_BYTES: u64 = 2 * 1024 * 1024;

/// Safe UTF-8 byte boundary truncation helper (never panics on multi-byte characters).
pub fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn kill_process_group(pgid: u32) {
    if let Ok(id) = i32::try_from(pgid) {
        if id > 1 {
            // SAFETY: Negative PID sends SIGKILL to the entire child process group created via `process_group(0)`.
            unsafe {
                let _ = libc::kill(-id, libc::SIGKILL);
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessOutput {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl ProcessOutput {
    pub fn combined_output(&self) -> String {
        if self.stderr.is_empty() {
            self.stdout.clone()
        } else {
            format!("{}\n[stderr]\n{}", self.stdout, self.stderr)
        }
    }
}

#[derive(Debug, Clone)]
pub enum ProcessFailure {
    Spawn(String),
    Cancelled,
    TimedOut(u64),
    Wait(String),
}

/// Executes a child command in an isolated Unix process group (`process_group(0)`),
/// scrubbing host secret API keys, draining bounded `stdout` and `stderr` concurrently via
/// non-blocking channels, and killing the entire process group on exit, cancel, or timeout.
pub fn run_bounded_process(
    program: &str,
    args: &[&str],
    cwd: &Path,
    timeout: Duration,
    extra_scrubbed_envs: &[String],
    cancel_flag: Option<&AtomicBool>,
) -> Result<ProcessOutput, ProcessFailure> {
    if cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
        return Err(ProcessFailure::Cancelled);
    }

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    // Only import the environment needed by ordinary local tools. A card
    // may mark even an allowlisted variable as credential-bearing.
    cmd.env_clear();
    for &key in CHILD_ENV {
        if !extra_scrubbed_envs.iter().any(|secret| secret == key) {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| ProcessFailure::Spawn(e.to_string()))?;

    let pgid = child.id();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let (out_tx, out_rx) = mpsc::channel();
    let (err_tx, err_rx) = mpsc::channel();

    fn spawn_pipe_drainer<R: Read + Send + 'static>(pipe: Option<R>, tx: mpsc::Sender<Vec<u8>>) {
        thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = (&mut p).take(MAX_CAPTURE_BYTES).read_to_end(&mut buf);
                // Drain remaining bytes to EOF so the child never receives SIGPIPE/EPIPE on >2 MiB output.
                let _ = io::copy(&mut p, &mut io::sink());
            }
            let _ = tx.send(buf);
        });
    }
    spawn_pipe_drainer(stdout_pipe, out_tx);
    spawn_pipe_drainer(stderr_pipe, err_tx);

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                kill_process_group(pgid);
                break st;
            }
            Ok(None) => {
                if cancel_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    kill_process_group(pgid);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ProcessFailure::Cancelled);
                }
                if Instant::now() >= deadline {
                    kill_process_group(pgid);
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(ProcessFailure::TimedOut(timeout.as_secs()));
                }
                thread::sleep(PROCESS_POLL_INTERVAL);
            }
            Err(e) => {
                kill_process_group(pgid);
                let _ = child.kill();
                let _ = child.wait();
                return Err(ProcessFailure::Wait(e.to_string()));
            }
        }
    };

    let stdout_bytes = out_rx
        .recv_timeout(PIPE_DRAIN_TIMEOUT)
        .unwrap_or_default();
    let stderr_bytes = err_rx
        .recv_timeout(PIPE_DRAIN_TIMEOUT)
        .unwrap_or_default();

    Ok(ProcessOutput {
        success: status.success(),
        exit_code: status.code(),
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
    })
}
