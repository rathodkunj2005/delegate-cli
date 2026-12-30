//! Arguments, output and exit codes. JSON goes to stdout alone; everything a person must know besides it goes to stderr.
use crate::client::{Client, Feed};
use crate::daemon::{self, containing};
use crate::platform;
use crate::protocol::*;
use crate::runner;
use crate::stream::{Entry, Kind};
use crate::tui::{app, prefs::Preferences, review::Document, text::*, theme::{Accent, Depth, Paint, Theme}, transcript, view};
use crate::util::{clean, clip, iso8601, one_line, Result};
use std::cell::Cell;
use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use uuid::Uuid;

const HELP: &str = "delegate hands work to Claude Code and Codex, and keeps it going after you close the terminal.

  delegate                         Open the full screen
  delegate \"fix the tests\"         Open it and start a task in this folder
  delegate run \"…\"                 Start a task and print its output here. run - reads stdin
  delegate ls                      Tasks in this folder, --all for everywhere
  delegate open [task]             Open the full screen on a task
  delegate show <task>             Status, questions and result
  delegate logs <task>             Transcript, -f follows it
  delegate send <task> \"…\"         Reply, answer or ask for changes
  delegate diff <task>             What changed. --now also works while the agent does
  delegate commit <task> [message] Commit an accepted change on the task's branch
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
  delegate projects                Every project, with what waits in it
  delegate project new <name> [folder]          Add one. The folder is optional
  delegate project instructions <name> [\"…\"]   Show or set what every agent there is told. - reads stdin
  delegate project rename <name> <new name>     Also: folder <name> <path>, remove <name>
  delegate project move <task> <name>|none      Put a task in another project
  delegate usage                   How much of each limit is used
  delegate agents                  Which agents are ready
  delegate settings [name] [value] See or change settings
  delegate install                 Put delegate on your PATH
  delegate shutdown                Close the background service. Agents keep working

  -a, --agent claude|codex    -m, --model <name>    --plan           Plan before editing
  -p, --project <name>        Work in that project instead of this folder
  -d, --detach                --json                --request-id     Same ID, same task
  -y, --yes with --review-token <token>             Accept the review you read

Exit codes: 0 done or ready for review, 1 failed, 2 needs you, 64 wrong use.";

#[derive(Debug, Default, PartialEq)]
struct Call {
    words: Vec<String>, agent: Option<Agent>, model: Option<String>, plan: bool, request: Option<Uuid>, json: bool, detach: bool,
    follow: bool, all: bool, yes: bool, token: Option<String>, force: bool, now: bool, project: Option<String>,
}

#[derive(Debug)]
enum Problem { Usage(String), Failed(String) }
impl From<String> for Problem { fn from(message: String) -> Problem { Problem::Failed(message) } }
type Outcome<T> = std::result::Result<T, Problem>;
fn usage<T>(message: impl Into<String>) -> Outcome<T> { Err(Problem::Usage(message.into())) }

/// Each command, the options it takes, and how few and how many words follow it.
const COMMANDS: &[(&str, &[&str], usize, usize)] = &[
    ("run", &["agent", "model", "plan", "request-id", "json", "detach", "project"], 1, 1),
    ("projects", &["json"], 0, 0), ("project", &["yes"], 2, 4),
    ("ls", &["json", "all", "project"], 0, 0), ("show", &["json"], 1, 1), ("logs", &["follow"], 1, 1), ("send", &[], 2, 2), ("diff", &["json", "now"], 1, 1), ("commit", &[], 1, 2),
    ("accept", &["yes", "review-token"], 1, 1), ("check", &["agent"], 1, 1), ("switch", &[], 2, 3), ("fresh", &[], 1, 2), ("attach", &[], 2, 51),
    ("undo", &["yes"], 1, 1), ("start", &[], 1, 1), ("stop", &[], 1, 1), ("archive", &[], 1, 1), ("allow", &[], 1, 1), ("deny", &[], 1, 1), ("remember", &[], 1, 1),
    ("usage", &["json"], 0, 0), ("open", &["agent", "model", "plan", "project"], 0, 1), ("agents", &["json"], 0, 0), ("settings", &[], 0, 2), ("install", &["force"], 0, 0), ("shutdown", &[], 0, 0), ("help", &[], 0, 0), ("version", &[], 0, 0),
];

/// Options that also make sense for the full screen.
const SCREEN: [&str; 4] = ["agent", "model", "plan", "project"];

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
            "-p" | "--project" => { call.project = Some(value()?); "project" }
            "--request-id" => { let v = value()?; call.request = Some(Uuid::parse_str(&v).map_err(|_| Problem::Usage("--request-id needs a UUID.".into()))?); "request-id" }
            "--review-token" => { call.token = Some(value()?); "review-token" }
            "--plan" => { call.plan = true; "plan" }
            "--json" => { call.json = true; "json" }
            "-d" | "--detach" => { call.detach = true; "detach" }
            "-f" | "--follow" => { call.follow = true; "follow" }
            "--all" => { call.all = true; "all" }
            "-y" | "--yes" => { call.yes = true; "yes" }
            "--now" => { call.now = true; "now" }
            "--force" => { call.force = true; "force" }
            _ => return usage(format!("There is no option {name}. Run delegate help.")),
        };
        if inline.is_some() && !["agent", "model", "request-id", "review-token", "project"].contains(&option) { return usage(format!("{name} takes no value.")); }
        seen.push((option, name.to_string()));
    }
    // Words after "--" are never a command.
    let first = arguments.first().filter(|a| a.as_str() != "--").and(call.words.first()).map(|w| if w == "list" { "ls" } else if w == "retry" { "start" } else { w.as_str() }).unwrap_or("");
    let command = COMMANDS.iter().find(|c| c.0 == first);
    let (name, options, least, most) = match command {
        Some(command) => { call.words.remove(0); *command }
        None if call.words.is_empty() && seen.iter().all(|(o, _)| SCREEN.contains(o)) => return Ok((String::new(), call)),
        // One quoted sentence is a task. One bare word is more likely a mistyped command.
        None if call.words.len() == 1 && (literal || call.words[0].contains(char::is_whitespace)) => (if seen.iter().all(|(o, _)| SCREEN.contains(o)) { "say" } else { "run" }, COMMANDS[0].1, 1, 1),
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
    let result = parse(&arguments).and_then(|(name, call)| Tool::new().run(&name, call));
    match result {
        Ok(code) => code,
        Err(Problem::Usage(message)) => { complain(&message); 64 }
        Err(Problem::Failed(message)) => { complain(&message); 1 }
    }
}

/// The name this program was installed under. Next to the Mac app's `delegate` it is `delegate-cli`.
fn me() -> String { std::env::current_exe().ok().and_then(|p| Some(p.file_stem()?.to_str()?.to_string())).unwrap_or_else(|| "delegate".into()) }

/// Commands in a hint, under the name that runs this program.
fn named(text: &str) -> String { renamed(text, &me()) }
fn renamed(text: &str, me: &str) -> String {
    COMMANDS.iter().fold(text.to_string(), |text, (verb, ..)| text.replace(&format!("delegate {verb} "), &format!("{me} {verb} ")).replace(&format!("delegate {verb}."), &format!("{me} {verb}.")))
}

fn complain(message: &str) { eprintln!("delegate: {}", named(&clean(message))); }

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

struct Tool { client: Client, asks: bool, /** Set when a person reads this in a terminal. */ paint: Option<Paint>, width: usize, /** Whether the last thing printed wants space after it. */ apart: Cell<bool> }

impl Tool {
    fn new() -> Tool {
        let terminal = std::io::stdout().is_terminal();
        let paint = terminal.then(|| {
            platform::terminal::allow_colors();
            let preferences = Preferences::load(&app::preferences_file());
            let accent: Option<&'static Accent> = preferences.accent.as_deref().and_then(crate::tui::model::accent_named);
            Paint { theme: Theme::named(&preferences.theme, preferences.dark), accent, depth: Depth::detect(|name| std::env::var(name).ok()) }
        });
        // Wide windows keep a readable line.
        let width = platform::terminal::size().map_or(80, |s| s.0).clamp(40, 120);
        Tool { client: Client::new(), asks: std::io::stdin().is_terminal() && terminal, paint, width, apart: Cell::new(false) }
    }

    /// Prints rows the way the full screen draws them. False when the output is not a terminal.
    fn draw(&self, rows: impl IntoIterator<Item = Line>) -> bool {
        let Some(paint) = &self.paint else { return false };
        for row in rows { say(&row.truncated(self.width).paint(paint)); }
        true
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
            "help" => { if !self.draw(help_rows()) { say(&HELP.replace("\n  delegate", &format!("\n  {}", me()))); } return Ok(0); }
            "version" => { say(&format!("delegate {}", env!("CARGO_PKG_VERSION"))); return Ok(0); }
            "" | "open" | "say" if self.asks => {
                let open = if name == "open" && !call.words.is_empty() { self.client.ensure()?; Some(self.task(&call.words[0])?.id) } else { None };
                let prompt = if name == "say" { call.words.first().map(|w| w.trim().to_string()).filter(|w| !w.is_empty()) } else { None };
                let project = match &call.project { Some(name) => { self.client.ensure()?; Some(self.project(name)?) } None => None };
                app::run(self.folder()?.to_string_lossy().into_owned(), app::Start { prompt, agent: call.agent, model: call.model, access: None, plan: call.plan, open, project })?;
                return Ok(0);
            }
            "" | "open" => return usage("The interactive screen needs a terminal. Use delegate run, ls or show in scripts."),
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
        let name = if name == "say" { "run" } else { name };
        // Read before the service starts, so that wrong input has no effect at all.
        let words = call.words.clone();
        let prompt = match name { "run" => { let text = if words[0] == "-" { read_prompt()? } else { words[0].clone() }; let text = text.trim().to_string(); if text.is_empty() { return usage("Say what the task is."); } if text.len() > MAXIMUM_PROMPT { return usage("That prompt is too long."); }
            text } _ => String::new() };
        self.client.ensure()?;
        match name {
            "run" => self.start(prompt, call),
            "ls" => self.list(call),
            "projects" => self.projects(call.json),
            "project" => self.edit_project(&words, call.yes),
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
                let id = self.task(&words[0])?.id;
                let review = if call.now { match self.client.call(&Request::Changes { id }, 60)? { Reply::Review { review } => review, Reply::Failed { message } => return Err(message.into()), _ => return Err("The service gave another answer.".to_string().into()) } } else { self.client.review(id)? };
                if call.json { print_json(&review)?; } else { self.show_review(&review); }
                Ok(0)
            }
            "commit" => { let id = self.task(&words[0])?.id; self.change(Request::Commit { id, message: words.get(1).cloned().unwrap_or_default() }, 1_000) }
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
            "remember" => self.change(Request::Remember { text: words[0].clone(), directory: Some(self.folder()?.to_string_lossy().into_owned()), project_id: None }, 30),
            "usage" => { let (_, lines) = self.client.text(&Request::Usage {})?; if call.json { print_json(&lines)?; } else { self.facts("Usage", &lines); } Ok(0) }
            "agents" => {
                let agents = self.agents()?;
                if call.json { print_json(&agents)?; return Ok(0); }
                if !agents.is_empty() && self.draw(agents.iter().map(|a| row(vec![if a.usable { span(" ✓ ", ink(Color::Green)) } else { span(" ✗ ", ink(Color::Yellow)) }, span(pad(a.kind.name(), 13), STRONG), span(title(&a.status), PLAIN), span(a.model.as_ref().map(|m| format!(" · {}", title(m))).unwrap_or_default(), FAINT)]))) { return Ok(0); }
                for a in &agents { say(&format!("{:<12} {}{}", a.kind.name(), one_line(&a.status), a.model.as_ref().map(|m| format!(" · {}", one_line(m))).unwrap_or_default())); }
                if agents.is_empty() { say("No agents found. Install Claude Code or Codex, then sign in."); }
                Ok(0)
            }
            "settings" => match words.first() {
                None => { let lines = self.client.text(&Request::Settings { key: None, value: None })?.1; if !self.draw(settings_rows(&lines, self.width)) { lines.iter().for_each(|l| say(&clean(l))); } Ok(0) }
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
        let project_id = match &call.project { Some(name) => Some(self.project(name)?.id), None => None };
        let new = NewTask { own_computer: None, id, prompt, agent, model: call.model, directory: Some(self.folder()?.to_string_lossy().into_owned()), project_id, plan_first: call.plan, title: None, effort: None, access: None };
        if let Reply::Failed { message } = self.client.deliver(&Request::Create { new })? { return Err(message.into()); }
        let short = short_id(&id);
        if call.detach {
            if call.json { print_json(self.client.detail(id).map_err(|e| format!("Task {id} was created. {e} Use delegate show {short} --json."))?)?; } else { say(&short); }
            self.explain(id);
            return Ok(0);
        }
        if !call.json && !self.draw([line(format!("Task {short} · ctrl+c leaves, the agent keeps working"), FAINT)]) { say(&format!("Task {short}")); }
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
        let named = match &call.project { Some(name) => Some(self.project(name)?), None => None };
        let project = named.as_ref().or(containing(&platform::resolve(&self.folder()?), &board.projects)).map(|p| p.id);
        let tasks: Vec<&Task> = board.tasks.iter().filter(|t| call.all || t.project_id == project).collect();
        if call.json { print_json(&tasks)?; return Ok(0); }
        if self.paint.is_some() && !tasks.is_empty() {
            let place = if call.all { "All projects".into() } else if let Some(p) = &named { title(&p.name) } else { view::short(&self.folder()?.to_string_lossy(), &platform::home().to_string_lossy()) };
            self.draw([row(vec![span(" ◆ ", HEAD), span("Delegate", STRONG), span(format!("  {place}"), FAINT)])]);
            for (group, _) in view::GROUPS {
                let members: Vec<&&Task> = tasks.iter().filter(|t| t.group() == group).collect();
                if members.is_empty() { continue; }
                self.draw([blank(), view::headline(group, members.len())]);
                self.draw(members.iter().map(|t| view::task_row(t, span(format!("   {}  ", t.short()), FAINT), "●", false, call.all, self.width - 1)));
            }
            return Ok(0);
        }
        for group in Group::ALL {
            for task in tasks.iter().filter(|t| t.group() == group) {
                let place = if call.all { task.project.as_ref().map(|p| format!("{} · ", one_line(p))).unwrap_or_default() } else { String::new() };
                say(&format!("{}  {}  {place}{} · {}", task.short(), one_line(&task.title), task.agent.map_or("Personal", Agent::name), task.status()));
            }
        }
        if tasks.is_empty() { say(if call.all { "No tasks yet." } else if named.is_some() { "No tasks in this project." } else { "No tasks in this folder. Use --all to see every project." }); }
        Ok(0)
    }

    fn project(&self, name: &str) -> Outcome<Project> {
        let wanted = name.trim().to_lowercase();
        let path = std::path::absolute(self.folder()?.join(name)).map(|p| platform::resolve(&p)).unwrap_or_default();
        let all = self.client.board()?.projects;
        let by = |test: &dyn Fn(&Project) -> bool| all.iter().filter(|p| test(p)).cloned().collect::<Vec<_>>();
        let id = |p: &Project| p.id.to_string();
        let mut found = by(&|p| p.name.to_lowercase() == wanted);
        if found.is_empty() { found = by(&|p| (wanted.len() >= 4 && id(p).starts_with(&wanted)) || p.folder().is_some_and(|f| platform::resolve(Path::new(f)) == path)); }
        match found.len() {
            1 => Ok(found.remove(0)),
            0 => Err(Problem::Failed(format!("There is no project “{name}”. Run delegate projects."))),
            n => Err(Problem::Failed(format!("{n} projects are called “{name}”. Use the id or the folder of one: {}.", found.iter().map(|p| format!("{} {}", short_id(&p.id), p.path)).collect::<Vec<_>>().join(", ")))),
        }
    }

    fn projects(&self, json: bool) -> Outcome<i32> {
        let board = self.client.board()?;
        let count = |p: &Project, group: Group| board.tasks.iter().filter(|t| t.project_id == Some(p.id) && t.group() == group).count();
        if json {
            print_json(board.projects.iter().map(|p| serde_json::json!({ "id": id::text(&p.id), "name": p.name, "path": p.folder(), "folderMissing": p.folder().is_some_and(|f| !Path::new(f).is_dir()),
                "needsYou": count(p, Group::NeedsYou), "working": count(p, Group::Working), "review": count(p, Group::Review), "tasks": board.tasks.iter().filter(|t| t.project_id == Some(p.id)).count() })).collect::<Vec<_>>())?;
            return Ok(0);
        }
        let home = platform::home().to_string_lossy().into_owned();
        let facts = |p: &Project| {
            let place = p.folder().map_or("No folder".into(), |f| format!("{}{}", view::short(f, &home), if Path::new(f).is_dir() { "" } else { " (missing)" }));
            [(Group::NeedsYou, "need you"), (Group::Working, "running"), (Group::Review, "to review")].iter().filter_map(|(g, said)| Some(count(p, *g)).filter(|n| *n > 0).map(|n| format!("{n} {said}"))).chain([place]).collect::<Vec<_>>().join(" · ")
        };
        if board.projects.is_empty() { say("No projects yet. Starting a task in a folder adds one, and so does delegate project new."); return Ok(0); }
        if !self.draw(board.projects.iter().map(|p| row(vec![span(" ◆ ", HEAD), span(pad(&title(&p.name), 24), STRONG), span(format!("  {}", title(&facts(p))), FAINT)]))) {
            for p in &board.projects { say(&format!("{}  {}  {}", short_id(&p.id), one_line(&p.name), one_line(&facts(p)))); }
        }
        Ok(0)
    }

    fn edit_project(&self, words: &[String], yes: bool) -> Outcome<i32> {
        let (what, name, rest) = (words[0].as_str(), &words[1], &words[2..]);
        let folder = |path: &str| -> Outcome<String> { Ok(std::path::absolute(self.folder()?.join(path)).map_err(|e| e.to_string())?.to_string_lossy().into_owned()) };
        let save = |id: Uuid, name: Option<String>, path: Option<String>, instructions: Option<String>| self.change(Request::SaveProject { id, name, path, instructions }, 30);
        match (what, rest) {
            ("new", []) => save(Uuid::new_v4(), Some(name.clone()), None, None),
            ("new", [path]) => save(Uuid::new_v4(), Some(name.clone()), Some(folder(path)?), None),
            ("rename", [new]) => save(self.project(name)?.id, Some(new.clone()), None, None),
            ("folder", [path]) => save(self.project(name)?.id, None, Some(folder(path)?), None),
            ("instructions", []) => {
                let (_, lines) = self.client.text(&Request::Project { id: self.project(name)?.id })?;
                say(&lines.get(1).filter(|l| !l.is_empty()).map_or("No instructions yet.".into(), |l| clean(l)));
                Ok(0)
            }
            ("instructions", [text]) => { let text = if text == "-" { read_prompt()? } else { text.clone() }; save(self.project(name)?.id, None, None, Some(text)) }
            ("move", [project]) => { let id = self.task(name)?.id; let project_id = if project == "none" { None } else { Some(self.project(project)?.id) }; self.change(Request::MoveTask { id, project_id }, 30) }
            ("remove", []) => {
                let project = self.project(name)?;
                if !yes {
                    if !self.asks { return usage("This removes the project's name, notes and instructions, not its files or tasks. Add --yes to confirm."); }
                    if !self.ask(&format!("Remove {} with its notes and instructions? Its files and tasks stay.", one_line(&project.name))) { say("Nothing was removed."); return Ok(2); }
                }
                self.change(Request::RemoveProject { id: project.id }, 30)
            }
            _ => usage("Use: delegate project new|rename|folder|instructions|move|remove. Run delegate help."),
        }
    }

    /// Lines such as “name: fact”, as a table in a terminal.
    fn facts(&self, heading: &str, lines: &[String]) {
        if !self.draw([line(format!(" {heading}"), HEAD)].into_iter().chain(view::info_rows(lines, self.width))) { lines.iter().for_each(|l| say(&clean(l))); }
    }

    fn show_drawn(&self, detail: &Detail, brief: bool) {
        let task = &detail.task;
        let mut rows = vec![];
        let state = row(vec![span(format!("{} ", view::symbol(task, "●")), view::style(task)), span(task.status(), view::style(task))]);
        if brief { rows.extend([blank(), state]); }
        else {
            rows.push(Line::justified(row(vec![span("◆ ", HEAD), span(title(&task.title), STRONG)]), state, self.width - 1));
            let about = [Some(task.short()), task.agent.map(|a| a.name().into()), task.project.clone(), detail.branch.clone()];
            rows.push(line(format!("  {}", about.into_iter().flatten().map(|p| title(&p)).collect::<Vec<_>>().join(" · ")), FAINT));
        }
        if let Some(error) = detail.error.as_ref().filter(|e| !e.is_empty()) { rows.push(blank()); rows.extend(transcript::words(error, span("✗ ", ink(Color::Red)), self.width, PLAIN)); }
        if let Some(summary) = detail.summary.as_ref().filter(|s| !s.is_empty() && (!brief || detail.plan_ready)) { rows.push(blank()); rows.extend(transcript::words(summary, span("  ", PLAIN), self.width, PLAIN)); }
        for question in &detail.questions {
            rows.push(blank());
            rows.extend(transcript::words(&question.prompt, span("? ", ink(Color::Yellow)), self.width, STRONG));
            rows.extend(question.options.iter().enumerate().map(|(n, o)| row(vec![span(format!("  {}. {}", n + 1, title(&o.label)), PLAIN), span(if o.detail.is_empty() { String::new() } else { format!("  {}", title(&o.detail)) }, FAINT)])));
        }
        if let Some(location) = &detail.location { rows.extend([blank(), line(format!("  {}", title(location)), FAINT)]); }
        let files = &detail.changed_files;
        if !files.is_empty() {
            rows.extend([blank(), line(format!("  {} changed", crate::util::plural(files.len(), "file")), STRONG)]);
            rows.extend(files.iter().take(40).map(|f| line(format!("    {}", title(f)), FAINT)));
        }
        rows.push(blank());
        rows.extend(row(vec![span("› ", HEAD), span(named(&next_step(detail)), FAINT)]).wrapped(self.width, "  "));
        self.draw(rows);
    }

    fn show(&self, detail: &Detail, brief: bool) {
        if self.paint.is_some() { return self.show_drawn(detail, brief); }
        let task = &detail.task;
        if !brief {
            say(&one_line(&task.title));
            let about = [Some(task.short()), task.agent.map(|a| a.name().into()), task.project.clone(), detail.branch.clone()];
            say(&about.into_iter().flatten().map(|p| one_line(&p)).collect::<Vec<_>>().join(" · "));
        }
        say(task.status());
        if let Some(error) = detail.error.as_ref().filter(|e| !e.is_empty()) { say(&clean(error)); }
        if let Some(summary) = detail.summary.as_ref().filter(|s| !s.is_empty() && (!brief || detail.plan_ready)) { say(&format!("\n{}", clean(summary))); }
        for question in &detail.questions { say(&format!("\n{}", clean(&question.prompt))); for option in &question.options { say(&format!("  - {}", one_line(&option.label))); } }
        if let Some(location) = &detail.location { say(&format!("\n{}", one_line(location))); }
        if !detail.changed_files.is_empty() { say("\nChanged files"); for path in detail.changed_files.iter().take(40) { say(&format!("  {}", one_line(path))); } }
        say(&format!("\nNext: {}", named(&next_step(detail))));
    }

    fn show_review(&self, review: &Review) {
        if self.paint.is_some() {
            let document = Document::new(review);
            self.draw([document.summary()]);
            self.draw((0..document.count()).map(|n| document.line(n, self.width)));
            let notes = document.warnings.iter().map(|w| row(vec![span(" ! ", ink(Color::Yellow)), span(title(w), PLAIN)]));
            let effects = document.effects.iter().flatten().map(|e| row(vec![span(" → ", ACCENT), span(title(e), PLAIN)]));
            self.draw(std::iter::once(blank()).chain(notes.chain(effects).flat_map(|l| l.wrapped(self.width, "   "))));
            return;
        }
        say(clean(&review.text).trim_end_matches('\n'));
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
            if self.paint.is_some() {
                let rows = transcript::block(&entry, self.width, false);
                // Replies stand apart; the steps between them read as one list.
                let apart = !matches!(entry.kind, Kind::Tool | Kind::Result | Kind::Lifecycle) && !rows.is_empty();
                if rows.is_empty() { continue; }
                if self.apart.replace(apart) || apart { self.draw([blank()]); }
                self.draw(rows);
                continue;
            }
            let title = one_line(&entry.title);
            match entry.kind {
                Kind::Message => say(&format!("\n{}\n", clean(&entry.detail))),
                Kind::Person => say(&format!("> {}", clean(&entry.detail))),
                Kind::Error => say(&clean(if entry.detail.is_empty() { &entry.title } else { &entry.detail })),
                Kind::Warning => say(&title),
                Kind::Result if title.contains("failed") || title.contains("unknown") => say(&format!("  {title}\n{}", clip(&clean(&entry.detail), 600))),
                Kind::Result => {}
                Kind::Tool | Kind::Lifecycle | Kind::Outcome => say(&format!("  {title}")),
            }
        }
    }
}

/// Each setting with its value, and what it does underneath.
fn settings_rows(lines: &[String], width: usize) -> Vec<Line> {
    let mut rows = vec![line(" Settings", HEAD)];
    for text in lines.iter().flat_map(|l| l.lines()) {
        match text.split_once(" = ") {
            Some((name, value)) => rows.extend([blank(), row(vec![span(format!("   {}", pad(&title(name), 14)), STRONG), span(title(value), if value == "(default)" { FAINT } else { ACCENT })])]),
            None => rows.extend(line(format!("   {}", title(text)), FAINT).wrapped(width, "   ")),
        }
    }
    rows.extend([blank(), line("   delegate settings <name> <value> changes one", FAINT)]);
    rows
}

/// The help text, with each command set apart from what it does.
fn help_rows() -> Vec<Line> {
    let me = me();
    let mut rows = vec![row(vec![span(" ◆ ", HEAD), span("Delegate", STRONG), span(format!("  {}", env!("CARGO_PKG_VERSION")), FAINT)])];
    rows.extend(HELP.lines().enumerate().map(|(n, text)| {
        let split = text.char_indices().nth(35).map_or(text.len(), |c| c.0);
        match text.strip_prefix("  delegate") {
            Some(_) => row(vec![span(format!("   {me}"), FAINT), span(&text[10..split], STRONG), span(&text[split..], FAINT)]),
            None if n == 0 => line(format!("   {text}"), PLAIN),
            None => line(format!(" {text}"), FAINT),
        }
    }));
    rows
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hints_use_the_installed_name() {
        assert_eq!(renamed("delegate diff 1a, then delegate accept 1a. Run delegate settings.", "delegate-cli"), "delegate-cli diff 1a, then delegate-cli accept 1a. Run delegate-cli settings.");
        assert_eq!(renamed("Ask delegate nicely", "delegate-cli"), "Ask delegate nicely");
    }

    fn read(line: &str) -> std::result::Result<(String, Call), String> {
        parse(&line.split('|').map(Into::into).collect::<Vec<_>>()).map_err(|p| match p { Problem::Usage(m) | Problem::Failed(m) => m })
    }

    #[test]
    fn tasks_and_commands_are_told_apart() {
        assert_eq!(read("fix the tests").unwrap().0, "say");
        assert_eq!(read("fix the tests|--json").unwrap().0, "run");
        assert_eq!(read("--plan").unwrap().0, "");
        assert_eq!(read("--|ls").unwrap(), ("say".into(), Call { words: vec!["ls".into()], ..Call::default() }));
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
