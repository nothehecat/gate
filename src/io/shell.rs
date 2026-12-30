use std::io::{Read, Seek};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use crate::clock;
use crate::core::decide::Run;

const POLL: Duration = Duration::from_millis(20);

/// Runs a shell command in `dir`. A command still running at `deadline` is killed and counts as failed.
pub fn run(dir: &Path, command: &str, env: Option<(&str, &str)>, deadline: Instant) -> Result<Run> {
    run_into(std::io::stderr().into(), dir, command, env, deadline)
}

/// What the command prints, or `None` if it fails.
pub fn output(dir: &Path, command: &str, deadline: Instant) -> Result<Option<Vec<u8>>> {
    let mut file = tempfile::tempfile()?;
    let run = run_into(file.try_clone()?.into(), dir, command, None, deadline)?;
    file.rewind()?;
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    Ok(run.passed.then_some(bytes))
}

fn run_into(stdout: Stdio, dir: &Path, command: &str, env: Option<(&str, &str)>, deadline: Instant) -> Result<Run> {
    let started = clock::now();
    let mut shell = Command::new("sh");
    shell.args(["-c", command]).current_dir(dir).stdin(Stdio::null()).stdout(stdout).process_group(0);
    shell.envs(["CARGO_TARGET_DIR", "CARGO_BUILD_BUILD_DIR"].map(|name| (name, dir.join("target"))));
    shell.envs(env);
    let mut child = shell.spawn().with_context(|| format!("cannot start `{command}`"))?;
    let passed = wait(&mut child, deadline)?;
    Ok(Run { passed, seconds: clock::now().duration_since(started).as_secs() })
}

fn wait(child: &mut Child, deadline: Instant) -> Result<bool> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        if clock::now() >= deadline {
            Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).status()?;
            child.wait()?;
            return Ok(false);
        }
        std::thread::sleep(POLL);
    }
}
