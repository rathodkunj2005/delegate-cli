//! One agent turn. A runner is its own process, so the turn goes on when the terminal or the service ends.
use crate::platform::{self, Identity, Tree};
use crate::util::{write_atomic, Result};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const ARGUMENT: &str = "__run-turn";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Launch {
    pub program: PathBuf, pub arguments: Vec<String>, pub directory: PathBuf, pub input: String,
    pub environment: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Status { pub code: i32, pub stopped: bool, pub error: Option<String> }

pub fn output(run: &Path) -> PathBuf { run.join("output.jsonl") }
pub fn errors(run: &Path) -> PathBuf { run.join("errors.log") }

pub fn prepare(run: &Path, launch: &Launch) -> Result<()> {
    platform::private_dir(run).map_err(|e| e.to_string())?;
    write_atomic(&run.join("launch.json"), &serde_json::to_vec(launch).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

pub fn start(run: &Path) -> Result<()> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut command = Command::new(program);
    command.arg(ARGUMENT).arg(run).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = platform::spawn_detached(&mut command).map_err(|e| format!("The runner could not start: {e}"))?;
    // Without this a finished runner stays in the process list until the service ends.
    std::thread::spawn(move || { let _ = child.wait(); });
    Ok(())
}

/// Whoever creates this file owns the turn. It is never removed, so a turn cannot start twice.
fn claim(run: &Path, owner: Option<Identity>) -> bool {
    // The link appears with its content and fails when the name is taken, so nobody reads a half-written claim.
    let draft = run.join(format!("claim-{}", uuid::Uuid::new_v4()));
    let taken = std::fs::write(&draft, serde_json::to_vec(&owner).unwrap_or_default())
        .and_then(|()| std::fs::hard_link(&draft, run.join("claimed"))).is_ok();
    let _ = std::fs::remove_file(&draft);
    taken
}

#[derive(Debug, PartialEq)]
pub enum Condition { Working, Finished(Status), NeverStarted, Lost }

fn read<T: serde::de::DeserializeOwned>(path: PathBuf) -> Option<T> { serde_json::from_slice(&std::fs::read(path).ok()?).ok() }

pub fn condition(run: &Path) -> Condition {
    if let Some(status) = read::<Status>(run.join("status.json")) { return Condition::Finished(status); }
    if !run.join("claimed").exists() { return Condition::Working; }
    match read::<Option<Identity>>(run.join("claimed")).flatten() {
        Some(owner) if platform::is_alive(owner) => Condition::Working,
        // It may have finished between the two reads.
        _ => read::<Status>(run.join("status.json")).map(Condition::Finished).unwrap_or(Condition::Lost),
    }
}

/// After a restart: takes a turn that no runner has claimed, so that it can be queued again without running twice.
pub fn reclaim(run: &Path) -> Condition {
    if run.join("status.json").exists() || run.join("claimed").exists() { return condition(run); }
    if claim(run, None) { Condition::NeverStarted } else { condition(run) }
}

pub fn request_stop(run: &Path) { let _ = File::create(run.join("stop")); }

pub fn end_leftovers(run: &Path) {
    if let Some(agent) = read::<Identity>(run.join("agent.json")) { platform::end_leftover(agent); }
}

pub fn main(run: &Path) -> i32 {
    let Some(own) = platform::identity(std::process::id()) else { return 1 };
    if !claim(run, Some(own)) { return 1; }
    let status = execute(run).unwrap_or_else(|error| Status { code: 127, stopped: false, error: Some(error) });
    let code = status.code;
    let _ = write_atomic(&run.join("status.json"), &serde_json::to_vec(&status).unwrap_or_default());
    code
}

fn execute(run: &Path) -> Result<Status> {
    let launch: Launch = read(run.join("launch.json")).ok_or("The saved command could not be read.")?;
    if run.join("stop").exists() { return Ok(Status { code: 130, stopped: true, error: None }); }
    let text = |e: std::io::Error| e.to_string();
    // The agent writes straight to these files, so nothing is lost if this process ends first.
    let (out, err) = (File::create(output(run)).map_err(text)?, File::create(errors(run)).map_err(text)?);
    let mut command = Command::new(&launch.program);
    command.args(&launch.arguments).current_dir(&launch.directory).stdin(Stdio::piped()).stdout(out).stderr(err);
    for name in ["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT", "CLAUDE_CODE_SSE_PORT", platform::DATA_VARIABLE] { command.env_remove(name); }
    command.envs(launch.environment.iter().cloned());
    let mut tree = Tree::spawn(&mut command).map_err(|e| format!("{} could not start: {e}", launch.program.display()))?;
    if let Some(id) = platform::identity(tree.child.id()) { let _ = write_atomic(&run.join("agent.json"), &serde_json::to_vec(&id).unwrap_or_default()); }
    if let Some(mut input) = tree.child.stdin.take() {
        std::thread::spawn(move || { let _ = input.write_all(launch.input.as_bytes()); });
    }
    let mut stopping: Option<Instant> = None;
    loop {
        if let Some(status) = tree.child.try_wait().map_err(text)? {
            // An agent that was killed cannot clean up, and the tools it started would go on alone.
            if stopping.is_some() || platform::killed_by_signal(&status) { tree.end(true); }
            return Ok(Status { code: status.code().unwrap_or(137), stopped: stopping.is_some(), error: None });
        }
        match stopping {
            None if run.join("stop").exists() => { tree.end(false); stopping = Some(Instant::now()); }
            Some(since) if since.elapsed() > Duration::from_secs(5) => tree.end(true),
            _ => {}
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}
