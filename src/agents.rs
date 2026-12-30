//! Finding the agents, and the exact command for each kind of turn.
use crate::git::capture;
use crate::platform::{self, WriteLimit};
use crate::protocol::{Access, Agent, AgentInfo};
use crate::runner::Launch;
use crate::util::Result;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Install { pub agent: Agent, pub path: PathBuf, pub usable: bool, pub status: String }

impl Install {
    pub fn info(&self, model: Option<String>) -> AgentInfo { AgentInfo { kind: self.agent, usable: self.usable, status: self.status.clone(), model } }
}

/// Slow: asks the program about its sign-in.
pub fn detect(agent: Agent, path: Option<PathBuf>) -> Option<Install> {
    let path = path.or_else(|| platform::which(agent.key()))?;
    let args: &[&str] = match agent { Agent::ClaudeCode => &["auth", "status"], Agent::Codex => &["login", "status"], Agent::Acp => return None };
    let (usable, status) = match capture(Command::new(&path).args(args), Duration::from_secs(20)) {
        Err(error) => (path.is_file(), format!("Sign-in state unknown: {error}")),
        Ok(out) => read_status(agent, &String::from_utf8_lossy(&out.stdout), &out.stderr, out.ok),
    };
    Some(Install { agent, path, usable, status })
}

fn read_status(agent: Agent, stdout: &str, stderr: &str, ok: bool) -> (bool, String) {
    let signed_in = |how: &str| (true, if how.is_empty() { "Signed in".into() } else { format!("Signed in ({how})") });
    let unknown = (true, "Sign-in state unknown: unrecognised status output".to_string());
    let out = (false, "Not signed in".to_string());
    if agent == Agent::ClaudeCode {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(stdout) else { return unknown };
        return match value["loggedIn"].as_bool() {
            Some(true) => signed_in(value["subscriptionType"].as_str().or(value["authMethod"].as_str()).unwrap_or("")),
            Some(false) => out,
            None => unknown,
        };
    }
    let text = format!("{stdout}{stderr}").to_lowercase();
    if text.contains("not logged in") { out }
    else if text.contains("logged in using chatgpt") { signed_in("ChatGPT") }
    else if text.contains("logged in") { signed_in(if text.contains("api key") { "API key" } else { "" }) }
    else if ok { unknown } else { out }
}

/// What is really enforced for a turn, in words the person can read before saying yes.
#[derive(Clone, Debug, PartialEq)]
pub struct Limits { pub writes: String, pub gaps: Vec<String> }

const READS: &str = "Reads are not restricted: the agent can read any file your account can.";
const NETWORK: &str = "Network is not restricted.";
const SIGN_INS: &str = "The agent uses whatever its command line is already signed in to (GitHub, MCP servers, cloud tools).";

pub fn limits(agent: Agent, access: Access) -> Limits {
    let writes = match (agent, access) {
        (_, Access::SystemWide) => return Limits { writes: "Writes are not restricted.".into(), gaps: vec![] },
        (Agent::ClaudeCode, _) if platform::write_limit_name().is_none() => "Nothing on this computer limits Claude Code's writes. It is asked to stay in the task folder, but it can change any file your account can.".into(),
        (Agent::ClaudeCode, Access::ReadOnly) => format!("Writes are blocked everywhere except Claude Code's own state and temporary folders ({}).", platform::write_limit_name().unwrap_or_default()),
        (Agent::ClaudeCode, _) => format!("Writes are blocked outside the task folder, the project's git data, Claude Code's own state and temporary folders ({}).", platform::write_limit_name().unwrap_or_default()),
        (_, Access::ReadOnly) => "Codex's own sandbox: commands the model runs cannot write files.".into(),
        _ => "Codex's own sandbox: commands the model runs can write only inside the task folder, the project's git data and temporary folders.".into(),
    };
    let network = if agent == Agent::Codex && access == Access::ReadOnly { "Network is blocked for commands the model runs." } else { NETWORK };
    Limits { writes, gaps: vec![READS.into(), network.into(), SIGN_INS.into()] }
}

pub struct Turn<'a> {
    pub install: &'a Install, pub workspace: &'a Path, pub writable: Vec<PathBuf>, pub access: Access,
    pub model: Option<&'a str>, pub effort: Option<&'a str>,
    /// The session to continue, or None with the ID for a new one.
    pub resume: Option<&'a str>, pub new_session: String, pub prompt: String, pub run: &'a Path,
}

pub fn launch(turn: Turn) -> Result<Launch> {
    let text = |s: &str| s.to_string();
    let model = turn.model.filter(|m| !m.is_empty());
    let levels = turn.install.agent.efforts();
    // A level this agent does not have becomes its highest one, so switching agents never breaks a start.
    let effort = turn.effort.filter(|e| !e.is_empty()).and_then(|e| levels.iter().find(|l| **l == e).or(levels.last()));
    let (mut program, mut arguments, mut input) = (turn.install.path.clone(), Vec::new(), turn.prompt);
    let mut environment = vec![];
    match turn.install.agent {
        Agent::ClaudeCode => {
            arguments.extend(["-p", "--output-format", "stream-json", "--verbose", "--permission-mode", "bypassPermissions", "--json-schema", SCHEMA, "--append-system-prompt", INSTRUCTIONS].map(text));
            if let Some(model) = model { arguments.extend(["--model", model].map(text)); }
            if let Some(effort) = effort { arguments.extend(["--effort", effort].map(text)); }
            match turn.resume { Some(id) => arguments.extend(["--resume", id].map(text)), None => arguments.extend(["--session-id", &turn.new_session].map(text)) }
            if turn.access != Access::SystemWide && platform::write_limit_name().is_some() {
                let mut limit: WriteLimit = platform::agent_state();
                if turn.access == Access::Scoped { limit.folders.push(turn.workspace.into()); limit.folders.extend(turn.writable); }
                environment = platform::agent_environment();
                let (outer, mut prefix) = platform::limited(&program, &limit, turn.run)?;
                program = outer;
                prefix.append(&mut arguments);
                arguments = prefix;
            }
        }
        Agent::Codex => {
            let schema = turn.run.join("schema.json");
            std::fs::write(&schema, SCHEMA).map_err(|e| e.to_string())?;
            arguments.push(text("exec"));
            if let Some(id) = turn.resume { arguments.extend(["resume", id].map(text)); } else { input = format!("{INSTRUCTIONS}\n\n{input}"); }
            arguments.extend(["--json", "--skip-git-repo-check", "--output-schema", &schema.to_string_lossy()].map(text));
            if let Some(model) = model { arguments.extend(["-m", model].map(text)); }
            if let Some(effort) = effort { arguments.extend([text("-c"), format!("model_reasoning_effort=\"{effort}\"")]); }
            match turn.access {
                Access::SystemWide => arguments.push(text("--dangerously-bypass-approvals-and-sandbox")),
                Access::ReadOnly => arguments.extend(["-c", "sandbox_mode=\"read-only\""].map(text)),
                Access::Scoped => {
                    arguments.extend(["-c", "sandbox_mode=\"workspace-write\"", "-c", "sandbox_workspace_write.network_access=true"].map(text));
                    // A JSON string is also a valid TOML string.
                    let roots: Vec<String> = turn.writable.iter().map(|p| platform::resolve(p).to_string_lossy().into_owned()).collect();
                    if !roots.is_empty() { arguments.extend([text("-c"), format!("sandbox_workspace_write.writable_roots={}", serde_json::to_string(&roots).map_err(|e| e.to_string())?)]); }
                }
            }
            arguments.push(text("-"));
        }
        Agent::Acp => return Err("ACP agents do not work in this tool yet.".into()),
    }
    Ok(Launch { program, arguments, directory: turn.workspace.into(), input, environment })
}

pub const SCHEMA: &str = concat!(r#"{"type":"object","properties":{"status":{"type":"string","enum":["complete","needs_input","blocked"]},"summary":{"type":"string"},"questions":{"type":"array","items":{"type":"string"}},"input_requests":"#,
    r#"{"type":"array","maxItems":32,"items":{"type":"object","properties":{"id":{"type":"string","maxLength":100},"prompt":{"type":"string","maxLength":8000},"options":{"type":"array","maxItems":16,"items":{"type":"object","properties":{"id":{"type":"string","maxLength":100},"label":{"type":"string","maxLength":300},"detail":{"type":"string","maxLength":2000}},"required":["id","label","detail"],"additionalProperties":false}},"allowsMultiple":{"type":"boolean"},"allowsCustomAnswer":{"type":"boolean"}},"required":["id","prompt","options","allowsMultiple","allowsCustomAnswer"],"additionalProperties":false}},"#,
    r#""evidence":{"type":"array","items":{"type":"string"}},"deliverables":{"type":"array","items":{"type":"string"}},"subtasks":{"type":"array","items":{"type":"object","properties":{"title":{"type":"string"},"done":{"type":"boolean"}},"required":["title","done"],"additionalProperties":false}}},"required":["status","summary","questions","input_requests","evidence","deliverables","subtasks"],"additionalProperties":false}"#);

pub const INSTRUCTIONS: &str = "You are running inside Delegate, a task board. The person is not watching a terminal. When your turn ends you must return the structured report:
- status \"complete\": you judge the assignment finished. Put what you produced in summary, list the checks you actually ran and their real results in evidence, and list paths of files the person should open in deliverables. Use raw local file paths, not Markdown links. Never list a check you did not run.
- status \"needs_input\": you cannot proceed without an answer. Put each question in questions, one per entry, specific enough to answer in a sentence. Also put each question in input_requests with a stable id, its full prompt, actual options (id, label, detail), and allowsMultiple/allowsCustomAnswer. Use an empty options array and allowsCustomAnswer=true for an open question. Do not invent choices merely to fill the UI. Leave input_requests empty when input is not needed. Return this needs_input report rather than calling an interactive terminal question tool: Delegate resumes this same session after the person replies. The person may answer only part of a question set.
- status \"blocked\": something outside your control stopped you (missing access, failing tool, denied write). Say exactly what in summary.
subtasks is your own internal checklist for this task with honest done flags. Do not create tickets or tasks anywhere else.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_is_read_from_each_agent() {
        assert_eq!(read_status(Agent::ClaudeCode, r#"{"loggedIn":true,"subscriptionType":"max"}"#, "", true), (true, "Signed in (max)".into()));
        assert!(!read_status(Agent::ClaudeCode, r#"{"loggedIn":false}"#, "", false).0);
        assert!(!read_status(Agent::Codex, "", "Not logged in", false).0);
        assert_eq!(read_status(Agent::Codex, "", "Logged in using ChatGPT", true).1, "Signed in (ChatGPT)");
    }

    #[test]
    fn the_schema_is_json_and_the_prompt_is_never_an_argument() {
        serde_json::from_str::<serde_json::Value>(SCHEMA).unwrap();
        let run = tempfile::tempdir().unwrap();
        for agent in [Agent::ClaudeCode, Agent::Codex] {
            let install = Install { agent, path: "/x/agent".into(), usable: true, status: String::new() };
            let made = launch(Turn { install: &install, workspace: run.path(), writable: vec![run.path().into()], access: Access::Scoped, model: None, effort: Some("ultra"), resume: None, new_session: "s".into(), prompt: "SECRET PROMPT".into(), run: run.path() }).unwrap();
            assert!(made.input.contains("SECRET PROMPT") && !made.arguments.iter().any(|a| a.contains("SECRET")));
            assert!(made.arguments.iter().any(|a| a.contains(if agent == Agent::Codex { "ultra" } else { "max" })));
        }
    }
}
