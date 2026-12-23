//! Runs a command-line program (the user's Claude Code, Codex or Antigravity CLI) and collects its output.
//!
//! No shell: the program and its arguments come from the core. Cancelling (dropping) a run kills the program.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio::time::{sleep, sleep_until, Instant};
use usaige_core::accounts::EnvVar;

pub struct Output {
    pub exit_code: i32,
    pub stdout: String,
}

#[derive(Debug)]
pub enum Failure {
    TimedOut,
    CouldNotStart(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::TimedOut => write!(f, "The command took too long."),
            Failure::CouldNotStart(reason) => write!(f, "Couldn't start the command: {reason}"),
        }
    }
}

pub struct Run<'a> {
    pub program: &'a Path,
    pub args: &'a [String],
    /// Written to stdin, which then stays open until the program is done (some programs stop when stdin closes).
    pub input: Option<&'a str>,
    pub working_dir: Option<&'a Path>,
    /// Set on top of Usaige's own environment.
    pub env: &'a [EnvVar],
    pub timeout: Duration,
    /// When this turns true for the output so far, the program is stopped and the output returned as a success.
    pub is_done: Option<fn(&str) -> bool>,
    /// Also collect what the program writes to stderr (appended after stdout), for CLIs that report there.
    pub include_errors: bool,
}

impl Run<'_> {
    /// Finishes when the program has exited and its output is closed (or 1 s after exit, in case a child process
    /// keeps the output open).
    pub async fn output(self) -> Result<Output, Failure> {
        let mut cmd = Command::new(self.program);
        cmd.args(self.args)
            .env("PATH", child_path(self.program))
            .envs(self.env.iter().map(|v| (&v.name, &v.value)))
            .stdin(if self.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(if self.include_errors {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .kill_on_drop(true);
        if let Some(dir) = self.working_dir {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            /// No console window flashing up for `claude`.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| Failure::CouldNotStart(e.to_string()))?;
        // Keep stdin alive (open) for the whole run.
        let mut stdin = child.stdin.take();
        if let (Some(input), Some(pipe)) = (self.input, stdin.as_mut()) {
            let _ = pipe.write_all(input.as_bytes()).await;
            let _ = pipe.flush().await;
        }
        let mut stdout = child.stdout.take().expect("stdout is piped");
        let errors = child.stderr.take().map(|mut pipe| {
            tokio::spawn(async move {
                let mut text = Vec::new();
                let _ = pipe.read_to_end(&mut text).await;
                text
            })
        });

        let deadline = sleep_until(Instant::now() + self.timeout);
        let grace = sleep(Duration::from_secs(365 * 86_400));
        tokio::pin!(deadline, grace);
        let mut out = Vec::new();
        let mut buf = [0u8; 8192];
        let mut exit: Option<i32> = None;
        let mut closed = false;

        loop {
            if closed {
                if let Some(code) = exit {
                    if let Some(task) = errors {
                        if let Ok(Ok(text)) =
                            tokio::time::timeout(Duration::from_secs(1), task).await
                        {
                            out.push(b'\n');
                            out.extend_from_slice(&text);
                        }
                    }
                    return Ok(Output {
                        exit_code: code,
                        stdout: String::from_utf8_lossy(&out).into_owned(),
                    });
                }
            }
            tokio::select! {
                read = stdout.read(&mut buf), if !closed => match read {
                    Ok(0) | Err(_) => closed = true,
                    Ok(n) => {
                        out.extend_from_slice(&buf[..n]);
                        if let Some(done) = self.is_done {
                            let text = String::from_utf8_lossy(&out);
                            if done(&text) {
                                drop(stdin.take());
                                let _ = child.kill().await;
                                return Ok(Output { exit_code: 0, stdout: text.into_owned() });
                            }
                        }
                    }
                },
                status = child.wait(), if exit.is_none() => {
                    exit = Some(status.ok().and_then(|s| s.code()).unwrap_or(-1));
                    grace.as_mut().reset(Instant::now() + Duration::from_secs(1));
                },
                _ = &mut grace, if exit.is_some() && !closed => closed = true,
                _ = &mut deadline => {
                    drop(stdin.take());
                    let _ = child.kill().await;
                    return Err(Failure::TimedOut);
                }
            }
        }
    }
}

/// PATH for child programs: the folder of the program itself (an npm or nvm install keeps `node` next to
/// `claude`), the usual install folders, then the app's own PATH (apps started from a desktop menu often get a
/// minimal one).
fn child_path(program: &Path) -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(parent) = program.parent() {
        dirs.push(parent.to_path_buf());
    }
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local").join("bin"));
    }
    #[cfg(not(windows))]
    dirs.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    let mut unique: Vec<PathBuf> = Vec::new();
    for d in dirs {
        if !unique.contains(&d) {
            unique.push(d);
        }
    }
    std::env::join_paths(unique).unwrap_or_default()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Vec<String> {
        vec!["-c".into(), script.into()]
    }

    #[tokio::test]
    async fn collects_output_and_exit_code() {
        let args = sh("echo hello; exit 3");
        let out = Run {
            program: Path::new("/bin/sh"),
            args: &args,
            input: None,
            working_dir: None,
            env: &[],
            timeout: Duration::from_secs(5),
            is_done: None,
            include_errors: false,
        }
        .output()
        .await
        .unwrap();
        assert_eq!(out.exit_code, 3);
        assert_eq!(out.stdout.trim(), "hello");
    }

    #[tokio::test]
    async fn stops_when_done_and_keeps_stdin_open() {
        // `cat` echoes stdin and would run forever while stdin stays open.
        let out = Run {
            program: Path::new("/bin/cat"),
            args: &[],
            input: Some("first\nDONE\n"),
            working_dir: None,
            env: &[],
            timeout: Duration::from_secs(5),
            is_done: Some(|s| s.contains("DONE")),
            include_errors: false,
        }
        .output()
        .await
        .unwrap();
        assert!(out.stdout.contains("first"));
    }

    #[tokio::test]
    async fn includes_errors_when_asked() {
        let args = sh("echo out; echo err >&2; exit 1");
        let out = Run {
            program: Path::new("/bin/sh"),
            args: &args,
            input: None,
            working_dir: None,
            env: &[],
            timeout: Duration::from_secs(5),
            is_done: None,
            include_errors: true,
        }
        .output()
        .await
        .unwrap();
        assert_eq!(out.exit_code, 1);
        assert!(
            out.stdout.contains("out") && out.stdout.contains("err"),
            "{}",
            out.stdout
        );
    }

    #[tokio::test]
    async fn adds_to_the_environment() {
        let args = sh("echo \"$USAIGE_TEST in $HOME\"");
        let env = [EnvVar {
            name: "USAIGE_TEST".into(),
            value: "a folder".into(),
        }];
        let out = Run {
            program: Path::new("/bin/sh"),
            args: &args,
            input: None,
            working_dir: None,
            env: &env,
            timeout: Duration::from_secs(5),
            is_done: None,
            include_errors: false,
        }
        .output()
        .await
        .unwrap();
        let home = std::env::var("HOME").unwrap_or_default();
        assert_eq!(out.stdout.trim(), format!("a folder in {home}").trim());
    }

    #[tokio::test]
    async fn times_out() {
        let args = sh("sleep 5");
        let r = Run {
            program: Path::new("/bin/sh"),
            args: &args,
            input: None,
            working_dir: None,
            env: &[],
            timeout: Duration::from_millis(200),
            is_done: None,
            include_errors: false,
        }
        .output()
        .await;
        assert!(matches!(r, Err(Failure::TimedOut)));
    }

    #[tokio::test]
    async fn missing_program_fails_to_start() {
        let r = Run {
            program: Path::new("/nonexistent/claude"),
            args: &[],
            input: None,
            working_dir: None,
            env: &[],
            timeout: Duration::from_secs(1),
            is_done: None,
            include_errors: false,
        }
        .output()
        .await;
        assert!(matches!(r, Err(Failure::CouldNotStart(_))));
    }
}
