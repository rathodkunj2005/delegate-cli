//! Arguments, output and exit codes. JSON goes to stdout alone; everything a person must know besides it goes to stderr.
use crate::client::Client;
use crate::daemon::{self, containing};
use crate::platform;
use crate::protocol::*;
use crate::runner;
use crate::stream::{Entry, Kind};
use crate::util::{clean, clip, iso8601, one_line, Result};
use std::io::{BufRead, IsTerminal, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

const HELP: &str = "delegate hands work to Claude Code and Codex, and keeps it going after you close the terminal.

  delegate \"fix the tests\"          Start a task in this folder and watch it
  delegate run \"…\"                 The same. run - reads the task from stdin
  delegate ls                      Tasks in this folder, --all for everywhere
  delegate show <task>             Status, questions and result
  delegate logs <task>             Transcript, -f follows it
  delegate send <task> \"…\"         Reply, answer or ask for changes
  delegate diff <task>             What changed
  delegate accept <task>           Review, confirm and accept. Also approves a plan
  delegate undo <task>             Put back what the task changed
  delegate check <task> -a codex   Another agent judges the change
  delegate switch <task> codex     Continue with another agent, with an optional note
  delegate fresh <task>            Continue in a new session, with an optional note
  delegate attach <task> <file>…   Give the agent files
  delegate start <task>            Start or retry
  delegate stop <task>             Stop the agent
  delegate archive <task>          Archive
  delegate allow <task>            Answer yes to what a task is waiting for. deny answers no
  delegate remember \"…\"            Tell every later task in this project
  delegate usage                   How much of each limit is used
  delegate agents                  Which agents are ready
  delegate settings [name] [value] See or change settings
  delegate install                 Put delegate on your PATH
  delegate shutdown                Close the background service. Agents keep working

  -a, --agent claude|codex    -m, --model <name>    --plan           Plan before editing
  -d, --detach                --json                --request-id     Same ID, same task
  -y, --yes with --review-token <token>             Accept without a question, for the review you read

Exit codes: 0 done or ready for review, 1 failed, 2 needs you, 64 wrong use.";

#[derive(Debug, Default, PartialEq)]
struct Call {
    words: Vec<String>, agent: Option<Agent>, model: Option<String>, plan: bool, request: Option<Uuid>, json: bool, detach: bool,
    follow: bool, all: bool, yes: bool, token: Option<String>, force: bool,
}

#[derive(Debug)]
enum Problem { Usage(String), Failed(String) }
impl From<String> for Problem { fn from(message: String) -> Problem { Problem::Failed(message) } }
type Outcome<T> = std::result::Result<T, Problem>;
fn usage<T>(message: impl Into<String>) -> Outcome<T> { Err(Problem::Usage(message.into())) }

/// Each command, the options it takes, and how few and how many words follow it.
const COMMANDS: &[(&str, &[&str], usize, usize)] = &[
    ("run", &["agent", "model", "plan", "request-id", "json", "detach"], 1, 1),
    ("ls", &["json", "all"], 0, 0), ("show", &["json"], 1, 1), ("logs", &["follow"], 1, 1), ("send", &[], 2, 2), ("diff", &["json"], 1, 1),
    ("accept", &["yes", "review-token"], 1, 1), ("check", &["agent"], 1, 1), ("switch", &[], 2, 3), ("fresh", &[], 1, 2), ("attach", &[], 2, 51),
    ("undo", &["yes"], 1, 1), ("start", &[], 1, 1), ("stop", &[], 1, 1), ("archive", &[], 1, 1), ("allow", &[], 1, 1), ("deny", &[], 1, 1), ("remember", &[], 1, 1),
    ("usage", &["json"], 0, 0), ("open", &[], 0, 1), ("agents", &["json"], 0, 0), ("settings", &[], 0, 2), ("install", &["force"], 0, 0), ("shutdown", &[], 0, 0), ("help", &[], 0, 0), ("version", &[], 0, 0),
];

fn parse(arguments: &[String]) -> Outcome<(String, Call)> {
    let (mut call, mut seen) = (Call::default(), Vec::new());
    let mut rest = arguments.iter();
    let mut literal = false;
    while let Some(argument) = rest.next() {
        if literal || argument == "-" || !argument.starts_with('-') { call.words.push(argument.clone()); continue; }
        let (name, inline) = match argument.split_once('=') { Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())), _ => (argument.as_str(), None) };
        let mut value = || inline.clone().or_else(|| rest.next().cloned()).filter(|v| !v.is_empty()).ok_or(Problem::Usage(format!("{name} needs a value.")));
        let option = match name {
            "--" => { literal = true; continue; }
            "-h" | "--help" => return Ok(("help".into(), Call::default())),
            "-v" | "--version" => return Ok(("version".into(), Call::default())),
            "-a" | "--agent" => { let v = value()?; call.agent = Some(Agent::parse(&v).ok_or(Problem::Usage(format!("There is no agent “{v}”. Use claude or codex.")))?); "agent" }
            "-m" | "--model" => { call.model = Some(value()?); "model" }
            "--request-id" => { let v = value()?; call.request = Some(Uuid::parse_str(&v).map_err(|_| Problem::Usage("--request-id needs a UUID.".into()))?); "request-id" }
            "--review-token" => { call.token = Some(value()?); "review-token" }
            "--plan" => { call.plan = true; "plan" }
            "--json" => { call.json = true; "json" }
            "-d" | "--detach" => { call.detach = true; "detach" }
            "-f" | "--follow" => { call.follow = true; "follow" }
            "--all" => { call.all = true; "all" }
            "-y" | "--yes" => { call.yes = true; "yes" }
            "--force" => { call.force = true; "force" }
            _ => return usage(format!("There is no option {name}. Run delegate help.")),
        };
        if inline.is_some() && !["agent", "model", "request-id", "review-token"].contains(&option) { return usage(format!("{name} takes no value.")); }
        seen.push((option, name.to_string()));
    }
    // Words after "--" are never a command.
    let first = arguments.first().filter(|a| a.as_str() != "--").and(call.words.first()).map(|w| if w == "list" { "ls" } else if w == "retry" { "start" } else { w.as_str() }).unwrap_or("");
    let command = COMMANDS.iter().find(|c| c.0 == first);
    let (name, options, least, most) = match command {
        Some(command) => { call.words.remove(0); *command }
        None if call.words.is_empty() && seen.is_empty() => return Ok((String::new(), call)),
        // One quoted sentence is a task. One bare word is more likely a mistyped command.
        None if call.words.len() == 1 && (literal || call.words[0].contains(char::is_whitespace)) => ("run", COMMANDS[0].1, 1, 1),
        None => return usage(match call.words.first() { Some(w) => format!("There is no command “{w}”. Put a task in quotes, or run delegate help."), None => "Say what the task is.".into() }),
    };
    if let Some((_, wrong)) = seen.iter().find(|(o, _)| !options.contains(o)) { return usage(format!("delegate {name} does not take {wrong}.")); }
    if call.words.len() < least { return usage(match name { "run" | "remember" => "Say it in quotes after the command.".into(), _ => format!("delegate {name} needs more. Run delegate help.") }); }
    if call.words.len() > most { return usage(format!("delegate {name} got too many words. Put a sentence in quotes.")); }
    if call.token.is_some() && !call.yes { return usage("--review-token only goes with --yes."); }
    Ok((name.into(), call))
}

pub fn main(arguments: Vec<String>) -> i32 {
    match arguments.first().map(String::as_str) {
        Some(runner::ARGUMENT) if arguments.len() == 2 => return runner::main(Path::new(&arguments[1])),
        Some(daemon::ARGUMENT) if arguments.len() == 2 => return daemon::main(Path::new(&arguments[1])),
        Some(platform::SANDBOX_ARGUMENT) => { eprintln!("{}", platform::become_limited(&arguments[1..])); return 126; }
        _ => {}
    }
    let result = parse(&arguments).and_then(|(name, call)| Tool { client: Client::new(), terminal: std::io::stdout().is_terminal(), asks: std::io::stdin().is_terminal() && std::io::stdout().is_terminal() }.run(&name, call));
    match result {
        Ok(code) => code,
        Err(Problem::Usage(message)) => { complain(&message); 64 }
        Err(Problem::Failed(message)) => { complain(&message); 1 }
    }
}

fn complain(message: &str) { eprintln!("delegate: {}", clean(message)); }

/// Writes to stdout. A closed pipe, as in "delegate logs | head", ends the program quietly.
fn say(text: &str) { if writeln!(std::io::stdout(), "{text}").is_err() { std::process::exit(0); } }

fn print_json(value: impl serde::Serialize) -> Outcome<()> {
    let mut value = serde_json::to_value(value).map_err(|e| e.to_string())?;
    dates(&mut value);
    say(&serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?);
    Ok(())
}

/// The wire has seconds since 2001. Scripts get ISO 8601.
fn dates(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => for (key, value) in map {
            if key == "updatedAt" { if let Some(date) = value.as_f64() { *value = iso8601(date).into(); } } else { dates(value); }
        },
        serde_json::Value::Array(items) => items.iter_mut().for_each(dates),
        _ => {}
    }
}

fn exit_code(task: &Task) -> i32 {
    match (task.execution, task.group()) { (Execution::Failed | Execution::Interrupted, _) => 1, (_, Group::NeedsYou) => 2, _ => 0 }
}

fn read_prompt() -> Outcome<String> {
    let mut bytes = Vec::new();
    std::io::stdin().take(MAXIMUM_PROMPT as u64 + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() > MAXIMUM_PROMPT { return usage("That prompt is too long."); }
    String::from_utf8(bytes).or_else(|_| usage("Pipe UTF-8 text into delegate run -."))
}

struct Tool { client: Client, terminal: bool, asks: bool }

impl Tool {
    fn style(&self, code: &str, text: &str) -> String {
        if self.terminal && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty()) { format!("\x1b[{code}m{text}\x1b[0m") } else { text.into() }
    }
    fn status(&self, task: &Task) -> String {
        self.style(match task.group() { Group::NeedsYou => "33", Group::Working => "36", Group::Review => "35", Group::Todo => "0", Group::Done => "32" }, task.status())
    }
    fn folder(&self) -> Outcome<PathBuf> { Ok(std::env::current_dir().map_err(|e| format!("This folder is not available: {e}"))?) }

    fn ask(&self, question: &str) -> bool {
        print!("{question} [y/N] ");
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer).is_ok() && matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
    }

    fn task(&self, name: &str) -> Outcome<Task> {
        let wanted = name.to_lowercase();
        if wanted.len() < 4 { return usage("Use at least four characters of the task id from delegate ls."); }
        let mut found: Vec<Task> = self.client.board()?.tasks.into_iter().filter(|t| t.id.to_string().starts_with(&wanted) || t.id.simple().to_string().starts_with(&wanted)).collect();
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(Problem::Failed(format!("No task starts with “{name}”. Run delegate ls --all."))),
            n => Err(Problem::Failed(format!("“{name}” matches {n} tasks. Use more of the id."))),
        }
    }

    fn change(&self, request: Request, seconds: u64) -> Outcome<i32> {
        let message = self.client.change(&request, seconds)?;
        if !message.is_empty() { say(&clean(&message)); }
        Ok(0)
    }

    fn run(&self, name: &str, call: Call) -> Outcome<i32> {
        match name {
            "help" => { say(HELP); return Ok(0); }
            "version" => { say(&format!("delegate {}", env!("CARGO_PKG_VERSION"))); return Ok(0); }
            "" | "open" => return usage("The full screen is not built yet. Use delegate ls, show and run, or delegate help."),
            "install" => {
                let (path, folder) = platform::install(call.force)?;
                say(&format!("Installed {}", path.display()));
                let on_path = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|f| f == folder));
                if !on_path { say(&format!("Add {} to your PATH to use it.", folder.display())); }
                return Ok(0);
            }
            "shutdown" => { return match self.client.call(&Request::Shutdown {}, 10) { Ok(Reply::Failed { message }) => Err(message.into()), Ok(_) => { say("Closing. Agents keep working."); Ok(0) } Err(_) => { say("The background service is not running."); Ok(0) } }; }
            _ => {}
        }
        // Read before the service starts, so that wrong input has no effect at all.
        let words = call.words.clone();
        let prompt = match name { "run" => { let text = if words[0] == "-" { read_prompt()? } else { words[0].clone() }; let text = text.trim().to_string(); if text.is_empty() { return usage("Say what the task is."); } if text.len() > MAXIMUM_PROMPT { return usage("That prompt is too long."); } text } _ => String::new() };
        self.client.ensure()?;
        match name {
            "run" => self.start(prompt, call),
            "ls" => self.list(call),
            "show" => { let detail = self.client.detail(self.task(&words[0])?.id)?; if call.json { print_json(&detail)?; } else { self.show(&detail, false); } Ok(0) }
            "logs" => {
                let task = self.task(&words[0])?;
                if call.follow { return Ok(self.follow(task.id, true)?.1); }
                let mut feed = Feed::open(&self.client.detail(task.id)?.feed_path);
                self.print(feed.poll());
                Ok(0)
            }
            "send" => { let id = self.task(&words[0])?.id; self.change(Request::Send { id, text: words[1].clone() }, 30)?; self.explain(id); Ok(0) }
            "diff" => {
                let review = self.client.review(self.task(&words[0])?.id)?;
                if call.json { print_json(&review)?; } else { self.show_review(&review); }
                Ok(0)
            }
            "accept" => self.accept(self.task(&words[0])?, call),
            "check" => {
                let task = self.task(&words[0])?;
                let agents = self.client.board()?.agents;
                let agent = call.agent.or_else(|| agents.iter().filter(|a| a.usable).map(|a| a.kind).find(|a| Some(*a) != task.agent)).or(task.agent).ok_or("No agent is signed in.".to_string())?;
                let new_id = Uuid::new_v4();
                self.change(Request::Check { id: task.id, new_id, agent }, 120)?;
                say(&short_id(&new_id));
                self.explain(new_id);
                Ok(0)
            }
            "switch" => {
                let Some(agent) = Agent::parse(&words[1]) else { return usage(format!("There is no agent “{}”. Use claude or codex.", words[1])) };
                let id = self.task(&words[0])?.id;
                self.change(Request::SwitchAgent { id, agent, note: words.get(2).cloned().unwrap_or_default() }, 30)?;
                self.explain(id);
                Ok(0)
            }
            "fresh" => { let id = self.task(&words[0])?.id; self.change(Request::Fresh { id, note: words.get(1).cloned().unwrap_or_default() }, 30)?; self.explain(id); Ok(0) }
            "attach" => {
                let folder = self.folder()?;
                let paths = words[1..].iter().map(|p| std::path::absolute(folder.join(p)).map(|p| p.to_string_lossy().into_owned()).map_err(|e| Problem::Failed(e.to_string()))).collect::<Outcome<Vec<_>>>()?;
                self.change(Request::Attach { id: self.task(&words[0])?.id, paths }, 30)
            }
            "undo" => {
                let task = self.task(&words[0])?;
                if !call.yes {
                    if !self.asks { return usage("Undo changes files. Add --yes to confirm."); }
                    if !self.ask(&format!("Put back the files that “{}” changed?", one_line(&task.title))) { say("Nothing was changed."); return Ok(2); }
                }
                self.change(Request::Undo { id: task.id }, 600)
            }
            "start" => { let id = self.task(&words[0])?.id; self.change(Request::Retry { id }, 30)?; self.explain(id); Ok(0) }
            "stop" => self.change(Request::Stop { id: self.task(&words[0])?.id }, 30),
            "archive" => self.change(Request::Archive { id: self.task(&words[0])?.id }, 30),
            "allow" | "deny" => self.decide(&self.task(&words[0])?, name == "allow"),
            "remember" => self.change(Request::Remember { text: words[0].clone(), directory: Some(self.folder()?.to_string_lossy().into_owned()) }, 30),
            "usage" => { let (_, lines) = self.client.text(&Request::Usage {})?; if call.json { print_json(&lines)?; } else { lines.iter().for_each(|l| say(&clean(l))); } Ok(0) }
            "agents" => {
                let agents = self.agents()?;
                if call.json { print_json(&agents)?; return Ok(0); }
                for a in &agents { say(&format!("{:<12} {}{}", a.kind.name(), one_line(&a.status), a.model.as_ref().map(|m| format!(" · {}", one_line(m))).unwrap_or_default())); }
                if agents.is_empty() { say("No agents found. Install Claude Code or Codex, then sign in."); }
                Ok(0)
            }
            "settings" => match words.first() {
                None => { self.client.text(&Request::Settings { key: None, value: None })?.1.iter().for_each(|l| say(&clean(l))); Ok(0) }
                Some(key) => self.change(Request::Settings { key: Some(key.clone()), value: words.get(1).cloned() }, 60),
            },
            _ => usage("Run delegate help."),
        }
    }

    /// A service that just started needs a moment to find its agents.
    fn agents(&self) -> Outcome<Vec<AgentInfo>> {
        for _ in 0..50 { let agents = self.client.board()?.agents; if !agents.is_empty() { return Ok(agents); } std::thread::sleep(Duration::from_millis(100)); }
        Ok(vec![])
    }

    fn start(&self, prompt: String, call: Call) -> Outcome<i32> {
        let agent = match call.agent { Some(agent) => agent, None => self.agents()?.iter().find(|a| a.usable).map(|a| a.kind).ok_or("No agent is signed in. Run claude or codex once to sign in, then try again.".to_string())? };
        let id = call.request.unwrap_or_else(Uuid::new_v4);
        let new = NewTask { own_computer: None, id, prompt, agent, model: call.model, directory: Some(self.folder()?.to_string_lossy().into_owned()), project_id: None, plan_first: call.plan, title: None, effort: None, access: None };
        if let Reply::Failed { message } = self.client.deliver(&Request::Create { new })? { return Err(message.into()); }
        let short = short_id(&id);
        if call.detach {
            if call.json { print_json(self.client.detail(id).map_err(|e| format!("Task {id} was created. {e} Use delegate show {short} --json."))?)?; } else { say(&short); }
            self.explain(id);
            return Ok(0);
        }
        if !call.json { say(&self.style("2", &format!("Task {short}"))); }
        let (detail, code) = self.follow(id, !call.json).map_err(|e| format!("Task {id} was created. {} Use delegate show {short}, not a new run.", match e { Problem::Usage(m) | Problem::Failed(m) => m }))?;
        if call.json { print_json(&detail)?; } else { self.show(&detail, true); }
        Ok(code)
    }

    /// Prints new output until the task stops working or needs the person.
    fn follow(&self, id: Uuid, prints: bool) -> Outcome<(Detail, i32)> {
        let mut detail = self.detail_again(id)?;
        let mut feed = Feed::open(&detail.feed_path);
        loop {
            if prints { self.print(feed.poll()); }
            if !detail.task.is_working() { return Ok((detail.clone(), exit_code(&detail.task))); }
            if let Some(waiting) = &detail.task.waiting {
                if !prints || !self.asks { self.explain(id); return Ok((detail, 2)); }
                complain(waiting);
                self.describe(&detail.task)?;
                let yes = self.ask("Allow this?");
                self.decide(&detail.task, yes)?;
            }
            std::thread::sleep(Duration::from_millis(300));
            detail = self.detail_again(id)?;
        }
    }

    /// The service may close or be replaced while this terminal watches. The agent does not notice, so neither should the person.
    fn detail_again(&self, id: Uuid) -> Result<Detail> { self.client.detail(id).or_else(|_| { self.client.ensure()?; self.client.detail(id) }) }

    fn describe(&self, task: &Task) -> Outcome<()> {
        if let Some(a) = self.client.board()?.approval.filter(|a| a.task_id == task.id) {
            say(&format!("{} · {}", a.agent.name(), a.access));
            for line in std::iter::once(&a.writes).chain(&a.gaps) { say(&format!("  • {}", clean(line))); }
        }
        Ok(())
    }

    fn decide(&self, task: &Task, yes: bool) -> Outcome<i32> {
        let board = self.client.board()?;
        if let Some(a) = board.approval.filter(|a| a.task_id == task.id) { return self.change(Request::Approval { id: a.id, allow: yes }, 30); }
        let project = task.project_id.map(|p| id::text(&p));
        if let Some(s) = board.sharing.filter(|s| task.waiting.is_some() && project.as_ref() == Some(&s.id)) { return self.change(Request::Share { id: s.id, enabled: yes }, 30); }
        Err(Problem::Failed(if task.waiting.is_some() { "Another task asks first. Run delegate ls --all.".into() } else { "This task is not waiting for a yes or no.".into() }))
    }

    /// Best effort, on stderr: the command itself has already worked.
    fn explain(&self, id: Uuid) {
        let Ok(detail) = self.client.detail(id) else { return };
        if let Some(waiting) = &detail.task.waiting { complain(&format!("{waiting} Run delegate allow {} or delegate deny {0}.", detail.task.short())); if !self.asks { return; } let _ = self.describe(&detail.task); }
    }

    fn list(&self, call: Call) -> Outcome<i32> {
        let board = self.client.board()?;
        let project = containing(&platform::resolve(&self.folder()?), &board.projects).map(|p| p.id);
        let tasks: Vec<&Task> = board.tasks.iter().filter(|t| call.all || t.project_id == project).collect();
        if call.json { print_json(&tasks)?; return Ok(0); }
        for group in Group::ALL {
            for task in tasks.iter().filter(|t| t.group() == group) {
                let place = if call.all { task.project.as_ref().map(|p| format!("{} · ", one_line(p))).unwrap_or_default() } else { String::new() };
                say(&format!("{}  {}  {}", self.style("2", &task.short()), one_line(&task.title), self.style("2", &format!("{place}{} · ", task.agent.map_or("Personal", Agent::name))) + &self.status(task)));
            }
        }
        if tasks.is_empty() { say(if call.all { "No tasks yet." } else { "No tasks in this folder. Use --all to see every project." }); }
        Ok(0)
    }

    fn show(&self, detail: &Detail, brief: bool) {
        let task = &detail.task;
        if !brief {
            say(&self.style("1", &one_line(&task.title)));
            let about = [Some(task.short()), task.agent.map(|a| a.name().into()), task.project.clone(), detail.branch.clone()];
            say(&self.style("2", &about.into_iter().flatten().map(|p| one_line(&p)).collect::<Vec<_>>().join(" · ")));
        }
        say(&self.status(task));
        if let Some(error) = detail.error.as_ref().filter(|e| !e.is_empty()) { say(&clean(error)); }
        if let Some(summary) = detail.summary.as_ref().filter(|s| !s.is_empty() && (!brief || detail.plan_ready)) { say(&format!("\n{}", clean(summary))); }
        for question in &detail.questions { say(&format!("\n{}", clean(&question.prompt))); for option in &question.options { say(&format!("  - {}", one_line(&option.label))); } }
        if let Some(location) = &detail.location { say(&format!("\n{}", one_line(location))); }
        if !detail.changed_files.is_empty() { say("\nChanged files"); for path in detail.changed_files.iter().take(40) { say(&format!("  {}", one_line(path))); } }
        say(&self.style("2", &format!("\nNext: {}", next_step(detail))));
    }

    fn show_review(&self, review: &Review) {
        for line in clean(&review.text).lines() {
            let code = if !review.is_diff { "0" } else if line.starts_with("+++") || line.starts_with("---") || line.starts_with("diff ") { "1" } else if line.starts_with('+') { "32" } else if line.starts_with('-') { "31" } else if line.starts_with("@@") { "36" } else { "0" };
            say(&if code == "0" { line.to_string() } else { self.style(code, line) });
        }
        say("");
        for note in &review.warnings { say(&format!("  • {}", clean(note))); }
        for effect in review.accept_effects.iter().flatten() { say(&format!("  → {}", clean(effect))); }
    }

    fn accept(&self, task: Task, call: Call) -> Outcome<i32> {
        let detail = self.client.detail(task.id)?;
        let short = task.short();
        if let Some(token) = call.token.filter(|_| call.yes) { return self.change(Request::Accept { id: task.id, token }, 1_000); }
        if call.yes || !self.asks {
            return usage(if detail.plan_ready { format!("Read the plan with delegate show {short} --json, then pass its planToken with --yes --review-token.") }
                else { format!("Read delegate diff {short} --json, with its warnings and acceptEffects, then pass --yes --review-token <the reviewed token>.") });
        }
        let token = if detail.plan_ready {
            self.show(&detail, false);
            if !self.ask("Approve this plan and start building?") { say("Plan not approved."); return Ok(2); }
            detail.plan_token.unwrap_or_default()
        } else {
            let review = self.client.review(task.id)?;
            self.show_review(&review);
            if !self.ask("Accept this change?") { say("Nothing was accepted."); return Ok(2); }
            review.token
        };
        self.change(Request::Accept { id: task.id, token }, 1_000)
    }

    fn print(&self, entries: Vec<Entry>) {
        for entry in entries {
            let title = one_line(&entry.title);
            match entry.kind {
                Kind::Message => say(&format!("\n{}\n", clean(&entry.detail))),
                Kind::Person => say(&self.style("1", &format!("> {}", clean(&entry.detail)))),
                Kind::Error => say(&self.style("31", &clean(if entry.detail.is_empty() { &entry.title } else { &entry.detail }))),
                Kind::Warning => say(&self.style("33", &title)),
                Kind::Result if title.contains("failed") || title.contains("unknown") => say(&self.style("33", &format!("  {title}\n{}", clip(&clean(&entry.detail), 600)))),
                Kind::Result => {}
                Kind::Tool | Kind::Lifecycle => say(&self.style("2", &format!("  {title}"))),
            }
        }
    }
}

fn next_step(detail: &Detail) -> String {
    let id = detail.task.short();
    if detail.plan_ready { return format!("delegate accept {id} to start building, or delegate send {id} \"changes to the plan\""); }
    match detail.task.group() {
        Group::NeedsYou if detail.task.waiting.is_some() => format!("delegate allow {id}, or delegate deny {id}"),
        Group::NeedsYou if matches!(detail.task.execution, Execution::Failed | Execution::Interrupted | Execution::Blocked) => format!("delegate logs {id} to inspect the problem, then delegate start {id}"),
        Group::NeedsYou => format!("delegate send {id} \"your answer\""),
        Group::Review => format!("delegate diff {id}, then delegate accept {id}"),
        Group::Working => format!("delegate logs {id} --follow to watch; closing the terminal leaves the task running"),
        Group::Todo => format!("delegate start {id} when ready"),
        Group::Done => format!("delegate logs {id} to read the result"),
    }
}

/// Reads a transcript as it grows.
struct Feed { path: PathBuf, read: u64 }

impl Feed {
    fn open(path: &str) -> Feed { Feed { path: path.into(), read: 0 } }
    fn poll(&mut self) -> Vec<Entry> {
        let mut data = Vec::new();
        let Ok(mut file) = std::fs::File::open(&self.path) else { return vec![] };
        if file.seek(std::io::SeekFrom::Start(self.read)).is_err() || file.read_to_end(&mut data).is_err() { return vec![]; }
        let end = data.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        self.read += end as u64;
        String::from_utf8_lossy(&data[..end]).lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> std::result::Result<(String, Call), String> {
        parse(&line.split('|').map(Into::into).collect::<Vec<_>>()).map_err(|p| match p { Problem::Usage(m) | Problem::Failed(m) => m })
    }

    #[test]
    fn tasks_and_commands_are_told_apart() {
        assert_eq!(read("fix the tests").unwrap().0, "run");
        assert_eq!(read("--|ls").unwrap(), ("run".into(), Call { words: vec!["ls".into()], ..Call::default() }));
        assert!(read("lss").unwrap_err().contains("no command"));
        assert_eq!(read("list|--all").unwrap().0, "ls");
        let (name, call) = read("run|--agent=codex|-d|x y").unwrap();
        assert!(name == "run" && call.agent == Some(Agent::Codex) && call.detach && call.words == ["x y"]);
    }

    #[test]
    fn options_that_do_not_belong_are_refused() {
        for line in ["show|abcd|--plan", "accept|abcd|--review-token|x", "ls|--json=1", "run", "run|x y|--agent|gemini", "run|a b|c d", "--json"] { assert!(read(line).is_err(), "{line}"); }
    }
}
