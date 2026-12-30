//! Reads what an agent prints and turns it into the task's transcript.
use crate::protocol::{Agent, Question, QuestionOption};
use crate::util::{clip, first_line};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind { Lifecycle, Person, Message, Tool, Result, Warning, Error, /** What the turn came to, with the agent's report. */ Outcome }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub kind: Kind, pub title: String, #[serde(default)] pub detail: String, pub date: f64,
}

impl Entry {
    pub fn new(kind: Kind, title: impl Into<String>, detail: impl Into<String>) -> Entry { Entry { kind, title: title.into(), detail: detail.into(), date: crate::util::now() } }
    pub fn failed(&self) -> bool { self.kind == Kind::Result && self.title.contains("failed") }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Session(String),
    Feed(Entry),
    Allowance { used: Option<f64>, status: String, resets: Option<f64> },
    Ended { report: Option<String>, error: Option<String> },
}

pub struct Parser { agent: Agent, commands: HashSet<String>, last: Option<String> }

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> { value.get(key)?.as_str() }
fn base(path: &str) -> &str { path.rsplit(['/', '\\']).next().unwrap_or(path) }

impl Parser {
    pub fn new(agent: Agent) -> Parser { Parser { agent, commands: HashSet::new(), last: None } }

    pub fn line(&mut self, line: &str) -> Vec<Event> {
        let Ok(object) = serde_json::from_str::<Value>(line.trim()) else { return vec![] };
        let Some(kind) = text(&object, "type") else { return vec![] };
        match self.agent {
            Agent::ClaudeCode => self.claude(kind, &object),
            Agent::Codex => self.codex(kind, &object),
            Agent::Acp => match kind {
                "session" => text(&object, "id").map(|i| Event::Session(i.into())).into_iter().collect(),
                "message" => text(&object, "text").map(message).into_iter().collect(),
                "complete" => vec![Event::Ended { report: text(&object, "text").map(Into::into), error: (object["success"] != true).then(|| text(&object, "error").unwrap_or("The turn failed.").into()) }],
                _ => vec![],
            },
        }
    }

    fn unfinished(&mut self) -> Vec<Event> { self.commands.drain().map(|_| feed(Kind::Result, "Command outcome unknown", "")).collect() }

    fn claude(&mut self, kind: &str, object: &Value) -> Vec<Event> {
        match kind {
            "system" if text(object, "subtype") == Some("init") => {
                let Some(session) = text(object, "session_id") else { return vec![] };
                vec![Event::Session(session.into()), feed(Kind::Lifecycle, "Session started", text(object, "model").map(|m| format!("Model: {m}")).unwrap_or_default())]
            }
            "assistant" => object["message"]["content"].as_array().into_iter().flatten().filter_map(|block| match text(block, "type")? {
                "text" => text(block, "text").filter(|t| !t.trim().is_empty()).map(message),
                "tool_use" => {
                    let name = text(block, "name")?;
                    if matches!(name, "StructuredOutput" | "TodoWrite") { return None; }
                    if name == "Bash" && let Some(id) = text(block, "id") { self.commands.insert(id.into()); }
                    Some(feed(Kind::Tool, claude_tool(name, &block["input"]), clip(&block["input"].to_string(), 6000)))
                }
                _ => None,
            }).collect(),
            "user" => object["message"]["content"].as_array().into_iter().flatten().filter(|b| text(b, "type") == Some("tool_result")).filter_map(|block| {
                let is_command = text(block, "tool_use_id").is_some_and(|id| self.commands.remove(id));
                let output = match &block["content"] {
                    Value::String(s) => s.clone(),
                    Value::Array(parts) => parts.iter().filter_map(|p| text(p, "text")).collect::<Vec<_>>().join("\n"),
                    _ => String::new(),
                };
                if output == "Structured output provided successfully" { return None; }
                // A command without a clear flag is unknown. It is never shown as passed.
                let title = match block.get("is_error").and_then(Value::as_bool) {
                    _ if object["tool_use_result"]["interrupted"] == true || object["tool_use_result"].get("backgroundTaskId").is_some() => "Tool outcome unknown",
                    Some(true) => "Tool failed",
                    Some(false) => "Tool finished",
                    None if is_command => "Tool outcome unknown",
                    None => "Tool finished",
                };
                Some(feed(Kind::Result, title, clip(&output, 6000)))
            }).collect(),
            "rate_limit_event" => {
                let info = &object["rate_limit_info"];
                text(info, "status").map(|status| Event::Allowance { used: info["utilization"].as_f64(), status: status.into(), resets: info["resetsAt"].as_f64() }).into_iter().collect()
            }
            "result" => {
                let mut events = self.unfinished();
                let result = text(object, "result");
                let failed = object["is_error"] != false || text(object, "subtype") != Some("success");
                let report = match &object["structured_output"] {
                    Value::Null => result.filter(|t| t.trim_start().starts_with('{')).map(Into::into),
                    value => Some(value.to_string()),
                };
                events.push(Event::Ended { report, error: failed.then(|| result.or(text(object, "subtype")).unwrap_or("The turn failed.").to_string()) });
                events
            }
            _ => vec![],
        }
    }

    fn codex(&mut self, kind: &str, object: &Value) -> Vec<Event> {
        match kind {
            "thread.started" => text(object, "thread_id").map(|id| vec![Event::Session(id.into()), feed(Kind::Lifecycle, "Session started", "")]).unwrap_or_default(),
            "item.started" | "item.updated" | "item.completed" => self.codex_item(&object["item"], kind).into_iter().collect(),
            "turn.completed" => { let mut e = self.unfinished(); e.push(Event::Ended { report: self.last.take(), error: None }); e }
            "turn.failed" => {
                let problem = text(&object["error"], "message").unwrap_or("The turn failed.");
                let mut events = self.unfinished();
                events.extend([feed(Kind::Error, first_line(problem, 140), problem), Event::Ended { report: None, error: Some(problem.into()) }]);
                events
            }
            "error" => { let problem = text(object, "message").unwrap_or("Unknown error"); vec![feed(Kind::Error, first_line(problem, 140), problem)] }
            _ => vec![],
        }
    }

    fn codex_item(&mut self, item: &Value, phase: &str) -> Option<Event> {
        let completed = phase == "item.completed";
        match text(item, "type")? {
            "command_execution" => {
                let command = unwrap_shell(text(item, "command").unwrap_or(""));
                let key = text(item, "id").unwrap_or(command).to_string();
                if !completed {
                    self.commands.insert(key);
                    return (phase == "item.started").then(|| feed(Kind::Tool, format!("Run: {}", first_line(command, 140)), command));
                }
                self.commands.remove(&key);
                let status = text(item, "status");
                let code = item["exit_code"].as_i64().filter(|c| *c >= 0).filter(|c| matches!(status, None | Some("completed")) || (status == Some("failed") && *c != 0));
                let title = match code { Some(0) => "Command finished".into(), Some(c) => format!("Command failed (exit {c})"), None => "Command outcome unknown".into() };
                Some(feed(Kind::Result, title, clip(text(item, "aggregated_output").unwrap_or(""), 6000)))
            }
            "agent_message" if completed => {
                let said = text(item, "text")?;
                self.last = Some(said.into());
                (!said.trim_start().starts_with('{')).then(|| message(said))
            }
            "file_change" if completed => {
                let changes: Vec<_> = item["changes"].as_array()?.iter().filter_map(|c| Some((text(c, "kind").unwrap_or("update"), text(c, "path")?))).collect();
                let title = if let [(_, path)] = changes[..] { format!("Edit {}", base(path)) } else { format!("Edit {} files", changes.len()) };
                Some(feed(Kind::Tool, title, changes.iter().map(|(k, p)| format!("{k} {p}")).collect::<Vec<_>>().join("\n")))
            }
            "mcp_tool_call" if phase == "item.started" => Some(feed(Kind::Tool, format!("Tool: {}", [text(item, "server"), text(item, "tool")].into_iter().flatten().collect::<Vec<_>>().join(" › ")), "")),
            "web_search" if completed => Some(feed(Kind::Tool, format!("Web search: {}", first_line(text(item, "query").unwrap_or(""), 140)), "")),
            "error" if completed => { let m = text(item, "message").unwrap_or("Unknown warning"); Some(feed(Kind::Warning, first_line(m, 140), m)) }
            _ => None,
        }
    }
}

fn feed(kind: Kind, title: impl Into<String>, detail: impl Into<String>) -> Event { Event::Feed(Entry::new(kind, title, detail)) }
fn message(said: &str) -> Event { feed(Kind::Message, first_line(said, 140), said) }

fn unwrap_shell(command: &str) -> &str {
    for prefix in ["/bin/zsh -lc ", "/bin/bash -lc ", "bash -lc ", "zsh -lc "] {
        if let Some(inner) = command.strip_prefix(prefix) {
            return ['"', '\''].iter().find_map(|q| inner.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(inner);
        }
    }
    command
}

fn claude_tool(name: &str, input: &Value) -> String {
    let get = |key: &str| text(input, key).unwrap_or("");
    let line = |key: &str| first_line(get(key), 140);
    match name {
        "Bash" => format!("Run: {}", line("command")),
        "Read" => format!("Read {}", base(get("file_path"))),
        "Edit" | "MultiEdit" | "NotebookEdit" => format!("Edit {}", base(text(input, "file_path").unwrap_or(get("notebook_path")))),
        "Write" => format!("Write {}", base(get("file_path"))),
        "Grep" | "Glob" => format!("Search: {}", line("pattern")),
        "WebSearch" => format!("Web search: {}", line("query")),
        "WebFetch" => format!("Fetch {}", line("url")),
        "Task" | "Agent" => format!("Subagent: {}", line("description")),
        _ => match name.strip_prefix("mcp__") { Some(tool) => format!("Tool: {}", tool.replace("__", " › ")), None => format!("Tool: {name}") },
    }
}

/// What an agent says about its own turn. A claim, not a check.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Report {
    pub status: ReportStatus, pub summary: String, pub questions: Vec<String>, #[serde(default)] pub input_requests: Vec<Question>,
    pub evidence: Vec<String>, pub deliverables: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReportStatus { Complete, NeedsInput, Blocked }

impl Report {
    pub fn read(text: &str) -> Option<Report> {
        let mut report: Report = serde_json::from_str(text.trim()).ok()?;
        if !valid(&report.input_requests) { return None; }
        // A question that is only in the plain list still needs a place to answer it.
        for (n, prompt) in report.questions.iter().enumerate() {
            if !prompt.trim().is_empty() && !report.input_requests.iter().any(|q| &q.prompt == prompt) {
                report.input_requests.push(Question { id: format!("delegate-question-{}", n + 1), prompt: prompt.clone(), options: vec![], allows_multiple: false, allows_custom_answer: true });
            }
        }
        Some(report)
    }
}

fn valid(questions: &[Question]) -> bool {
    let id = |i: &str| !i.is_empty() && i.len() <= 100 && !i.chars().any(char::is_control);
    let unique = |ids: Vec<&String>| ids.iter().collect::<HashSet<_>>().len() == ids.len();
    let option = |o: &QuestionOption| id(&o.id) && !o.label.trim().is_empty() && o.label.chars().count() <= 300 && o.detail.chars().count() <= 2_000;
    questions.len() <= 32 && unique(questions.iter().map(|q| &q.id).collect()) && questions.iter().all(|q| {
        id(&q.id) && !q.prompt.trim().is_empty() && q.prompt.chars().count() <= 8_000 && q.options.len() <= 16
            && unique(q.options.iter().map(|o| &o.id).collect()) && (q.allows_custom_answer || !q.options.is_empty()) && q.options.iter().all(option)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(agent: Agent, lines: &[&str]) -> Vec<String> {
        let mut parser = Parser::new(agent);
        lines.iter().flat_map(|l| parser.line(l)).map(|e| match e { Event::Feed(f) => f.title, Event::Session(s) => format!("session {s}"), Event::Ended { error, .. } => format!("ended {error:?}"), Event::Allowance { status, .. } => status }).collect()
    }

    #[test]
    fn claude_commands_without_a_result_are_not_called_passed() {
        assert_eq!(titles(Agent::ClaudeCode, &[
            r#"{"type":"system","subtype":"init","session_id":"s1","model":"m"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hi"},{"type":"tool_use","id":"a","name":"Bash","input":{"command":"ls"}},{"type":"tool_use","id":"b","name":"Bash","input":{"command":"pwd"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","content":"x"}]}}"#,
            "not json",
            r#"{"type":"result","subtype":"success","is_error":false,"result":"ok"}"#,
        ]), ["session s1", "Session started", "Hi", "Run: ls", "Run: pwd", "Tool outcome unknown", "Command outcome unknown", "ended None"]);
    }

    #[test]
    fn a_result_without_an_error_flag_is_a_failure() {
        assert_eq!(titles(Agent::ClaudeCode, &[r#"{"type":"result","subtype":"success","result":"limit"}"#]), [r#"ended Some("limit")"#]);
    }

    #[test]
    fn codex_reports_its_last_message() {
        let mut parser = Parser::new(Agent::Codex);
        assert!(parser.line(r#"{"type":"item.completed","item":{"type":"agent_message","text":"{\"status\":\"complete\"}"}}"#).is_empty());
        assert_eq!(parser.line(r#"{"type":"turn.completed"}"#), [Event::Ended { report: Some(r#"{"status":"complete"}"#.into()), error: None }]);
        assert_eq!(titles(Agent::Codex, &[r#"{"type":"item.completed","item":{"type":"command_execution","command":"bash -lc 'x'","status":"failed","exit_code":0}}"#]), ["Command outcome unknown"]);
    }

    #[test]
    fn plain_questions_can_be_answered_and_bad_ones_are_refused() {
        let report = Report::read(r#"{"status":"needs_input","summary":"","questions":["Which?"],"input_requests":[],"evidence":[],"deliverables":[],"subtasks":[]}"#).unwrap();
        assert_eq!(report.input_requests[0].prompt, "Which?");
        assert!(Report::read(r#"{"status":"needs_input","summary":"","questions":[],"input_requests":[{"id":"a","prompt":"p","options":[],"allowsMultiple":false,"allowsCustomAnswer":false}],"evidence":[],"deliverables":[]}"#).is_none());
    }
}
