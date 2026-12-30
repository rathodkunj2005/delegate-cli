//! The whole tool from the outside: the real binary, its background service, and a scripted agent.
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct World { root: PathBuf, project: PathBuf }
struct Ran { code: i32, out: String, err: String }

const PROGRAM: &str = env!("CARGO_BIN_EXE_delegate");

fn agent() -> PathBuf { Path::new(PROGRAM).parent().unwrap().join("examples").join(format!("fake-agent{}", std::env::consts::EXE_SUFFIX)) }

impl World {
    /// Not in the temporary folder, because agents may write there.
    fn new(name: &str) -> World {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", &uuid::Uuid::new_v4().simple().to_string()[..8]));
        let world = World { project: root.join("project"), root };
        for folder in ["home", "project", "data"] { std::fs::create_dir_all(world.root.join(folder)).unwrap(); }
        std::fs::write(world.project.join("a.txt"), "one\n").unwrap();
        world
    }
    fn git(name: &str) -> World {
        let world = World::new(name);
        for args in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "T"], &["config", "user.email", "t@example.com"], &["config", "commit.gpgSign", "false"], &["config", "core.autocrlf", "false"], &["add", "."], &["commit", "-q", "-m", "start"]] { world.in_git(args); }
        world.ready();
        world
    }
    fn in_git(&self, args: &[&str]) -> String {
        let out = Command::new("git").args(args).current_dir(&self.project).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }
    fn ready(&self) {
        for agent_name in ["claude", "codex"] { self.ok(&["settings", &format!("{agent_name}.path"), agent().to_str().expect("run cargo build --examples first")]); }
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(PROGRAM);
        command.args(args).current_dir(&self.project).env("DELEGATE_HOME", self.root.join("data")).env("HOME", self.root.join("home")).env("USERPROFILE", self.root.join("home")).env("GIT_CEILING_DIRECTORIES", &self.root).env_remove("CLAUDE_CONFIG_DIR").stdin(Stdio::null());
        command
    }
    fn run(&self, args: &[&str]) -> Ran {
        let out = self.command(args).output().unwrap();
        Ran { code: out.status.code().unwrap_or(-1), out: String::from_utf8_lossy(&out.stdout).into_owned(), err: String::from_utf8_lossy(&out.stderr).into_owned() }
    }
    fn ok(&self, args: &[&str]) -> String { let ran = self.run(args); assert_eq!(ran.code, 0, "{args:?}: {}{}", ran.out, ran.err); ran.out.trim().to_string() }
    fn json(&self, args: &[&str]) -> Value { serde_json::from_str(&self.ok(args)).unwrap() }
    /// Starts a task and says yes to its first question.
    fn begin(&self, prompt: &str, more: &[&str]) -> String {
        let mut args = vec!["run", "-d", prompt];
        args.extend(more);
        let id = self.ok(&args);
        if self.show(&id)["task"]["waiting"].is_string() { self.ok(&["allow", &id]); }
        id
    }
    fn show(&self, id: &str) -> Value { self.json(&["show", id, "--json"]) }
    fn until(&self, id: &str, execution: &str) -> Value {
        let started = Instant::now();
        loop {
            let shown = self.show(id);
            if shown["task"]["execution"] == execution { return shown; }
            assert!(started.elapsed() < Duration::from_secs(30), "still {shown:#}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn finished(&self, prompt: &str) -> String { let id = self.begin(prompt, &[]); self.until(&id, "awaitingReview"); id }
    fn service(&self) -> u32 { serde_json::from_slice::<Value>(&std::fs::read(self.root.join("data/service.json")).unwrap()).unwrap()["owner"]["pid"].as_u64().unwrap() as u32 }
    fn token(&self, id: &str) -> String { self.json(&["diff", id, "--json"])["token"].as_str().unwrap().into() }
    fn accept(&self, id: &str, token: &str) -> Ran { self.run(&["accept", id, "--yes", "--review-token", token]) }
    fn text(&self, path: &str) -> String { std::fs::read_to_string(self.project.join(path)).unwrap_or_default() }
}

fn kill(pid: u32) {
    let done = if cfg!(windows) { Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).output() } else { Command::new("kill").args(["-9", &pid.to_string()]).output() };
    assert!(done.unwrap().status.success());
}
fn wait_for(what: &str, mut test: impl FnMut() -> bool) {
    let started = Instant::now();
    while !test() { assert!(started.elapsed() < Duration::from_secs(20), "{what}"); std::thread::sleep(Duration::from_millis(50)); }
}
fn alive(pid: u32) -> bool { delegate::platform::identity(pid).is_some() }

impl Drop for World {
    /// Leaves no process behind, also when a test fails.
    fn drop(&mut self) {
        let service = std::fs::read(self.root.join("data/service.json")).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).and_then(|v| v["owner"]["pid"].as_u64());
        let _ = self.command(&["shutdown"]).output();
        let closing = Instant::now();
        while service.is_some_and(|p| alive(p as u32)) && closing.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(20)); }
        let runs: Vec<PathBuf> = std::fs::read_dir(self.root.join("data/tasks")).into_iter().flatten().flatten()
            .flat_map(|t| std::fs::read_dir(t.path().join("runs")).into_iter().flatten().flatten()).map(|r| r.path()).collect();
        for run in &runs { let _ = std::fs::write(run.join("stop"), ""); }
        let started = Instant::now();
        while runs.iter().any(|r| r.join("claimed").exists() && !r.join("status.json").exists()) && started.elapsed() < Duration::from_secs(8) { std::thread::sleep(Duration::from_millis(50)); }
        if !std::thread::panicking() { let _ = std::fs::remove_dir_all(&self.root); }
    }
}

#[test]
fn a_change_is_reviewed_accepted_and_undone() {
    let w = World::git("accept");
    let id = w.finished("WRITE a.txt two\nWRITE new.txt new");
    assert_eq!(w.text("a.txt"), "one\n", "the project is not touched before accept");
    let diff = w.ok(&["diff", &id]);
    assert!(diff.contains("+two") && diff.contains("new.txt"), "{diff}");
    assert_eq!(w.run(&["accept", &id, "--yes"]).code, 64, "accept needs the token");
    assert_eq!(w.accept(&id, "guess").code, 1);
    w.ok(&["settings", "commit", "on"]);
    let stale = w.token(&id);
    let folder = PathBuf::from(w.show(&id)["workspace"].as_str().unwrap());
    std::fs::write(folder.join("a.txt"), "sneaky\n").unwrap();
    let refused = w.accept(&id, &stale);
    assert!(refused.code == 1 && refused.err.contains("Review it again"), "{}", refused.err);
    std::fs::write(folder.join("a.txt"), "two\n").unwrap();
    let accepted = w.accept(&id, &w.token(&id));
    assert!(accepted.code == 0 && accepted.out.contains("Committed"), "{}{}", accepted.out, accepted.err);
    let branch = w.show(&id)["branch"].as_str().unwrap().to_string();
    assert_eq!(w.in_git(&["show", &format!("{branch}:a.txt")]), "two");
    assert_eq!(w.run(&["undo", &id]).code, 64);
    w.ok(&["undo", &id, "--yes"]);
    assert_eq!(w.in_git(&["show", &format!("{branch}:a.txt")]), "one");
    assert_eq!(w.in_git(&["rev-list", "--count", "main"]), "1", "the project's own branch never moves");
}

#[test]
fn a_task_survives_its_service() {
    let w = World::git("crash");
    let id = w.begin("SAY before\nSLEEP 2500\nWRITE a.txt two\nSAY after", &[]);
    // The request holds the word too.
    wait_for("first words", || w.ok(&["logs", &id]).matches("before").count() == 2);
    let first = w.service();
    kill(first);
    wait_for("the service ends", || !alive(first));
    let shown = w.until(&id, "awaitingReview");
    assert_ne!(w.service(), first);
    assert_eq!(shown["changedFiles"], serde_json::json!(["a.txt"]));
    let log = w.ok(&["logs", &id]);
    assert_eq!((log.matches("before").count(), log.matches("after").count()), (2, 2), "once in the request and once from the agent: {log}");
    assert!(!w.root.join("data/tasks").join(shown["task"]["id"].as_str().unwrap().to_lowercase()).join("runs/2").exists(), "the turn did not run twice");
}

#[test]
fn stopping_ends_every_process_and_a_retry_continues() {
    let w = World::git("stop");
    let id = w.begin("CHILD child.pid\nSLEEP 60000", &[]);
    let folder = PathBuf::from(w.until(&id, "running")["workspace"].as_str().unwrap());
    let mut child = 0;
    wait_for("the child starts", || { child = std::fs::read_to_string(folder.join("child.pid")).ok().and_then(|t| t.parse().ok()).unwrap_or(0); child > 0 });
    assert!(alive(child));
    w.ok(&["stop", &id]);
    w.until(&id, "interrupted");
    wait_for("the child ends", || !alive(child));
    assert_eq!(w.run(&["accept", &id, "--yes", "--review-token", "x"]).code, 1);
    w.ok(&["start", &id]);
    assert_eq!(w.until(&id, "awaitingReview")["summary"], "resumed=true");
}

#[test]
fn the_same_request_makes_one_task() {
    let w = World::git("twice");
    let request = uuid::Uuid::new_v4().to_string();
    for _ in 0..2 { assert_eq!(w.ok(&["run", "-d", "SAY hi", "--request-id", &request]), request[..8]); }
    assert_eq!(w.json(&["ls", "--json"]).as_array().unwrap().len(), 1);
    let waiting = w.run(&["run", "SAY hi", "--json"]);
    assert_eq!(waiting.code, 2, "access was not allowed yet");
    serde_json::from_str::<Value>(&waiting.out).unwrap();
    assert!(waiting.err.contains("delegate allow"), "{}", waiting.err);
}

#[test]
fn an_agent_can_read_but_not_decide() {
    let w = World::git("guard");
    let id = w.finished("WRITE a.txt two");
    w.token(&id);
    let other = w.finished(&format!("DELEGATE {PROGRAM} ls --all\nDELEGATE {PROGRAM} stop {id}\nDELEGATE {PROGRAM} archive {id}"));
    let log = w.ok(&["logs", &other]);
    assert!(log.contains(&id) && log.matches("cannot change tasks").count() == 2, "{log}");
    assert_eq!(w.show(&id)["task"]["state"], "review");
}

#[test]
fn claude_cannot_write_outside_its_folder_where_this_system_can_stop_it() {
    let w = World::git("limit");
    let outside = w.root.join("outside.txt");
    let id = w.begin(&format!("WRITE {} x\nWRITE inside.txt x", outside.display()), &[]);
    w.until(&id, "awaitingReview");
    let limited = delegate::platform::write_limit_name().is_some();
    assert_eq!(outside.exists(), !limited);
    assert_eq!(w.show(&id)["changedFiles"], serde_json::json!(["inside.txt"]));
    let said = delegate::agents::limits(delegate::protocol::Agent::ClaudeCode, delegate::protocol::Access::Scoped).writes;
    assert_eq!(said.starts_with("Nothing on this computer limits"), !limited);
}

#[test]
fn a_plan_waits_for_approval_and_questions_for_an_answer() {
    let w = World::git("plan");
    let id = w.begin("WRITE a.txt two", &["--plan"]);
    let shown = w.until(&id, "awaitingInput");
    assert!(shown["planReady"] == true && shown["changedFiles"].as_array().unwrap().is_empty() == delegate::platform::write_limit_name().is_some(), "{shown:#}");
    assert_eq!(w.accept(&id, "old").code, 1);
    assert!(w.accept(&id, shown["planToken"].as_str().unwrap()).out.contains("Plan approved"));
    // Building needs more access than planning did.
    wait_for("the second access question", || w.show(&id)["task"]["waiting"].is_string());
    w.ok(&["allow", &id]);
    w.until(&id, "awaitingReview");
    w.ok(&["send", &id, "ASK"]);
    let asked = w.until(&id, "awaitingInput");
    assert_eq!(asked["questions"][0]["options"][0]["label"], "Apple");
    w.ok(&["send", &id, "Apple"]);
    w.until(&id, "awaitingReview");
}

#[test]
fn failures_are_reported_with_their_reason() {
    let w = World::git("fail");
    let id = w.begin("FAIL", &["-a", "codex"]);
    let shown = w.until(&id, "failed");
    assert_eq!(shown["error"], "fake failure");
    let watched = w.run(&["run", "FAIL", "-a", "codex"]);
    assert_eq!(watched.code, 1);
    w.ok(&["switch", &id, "claude", "SAY hello"]);
    w.ok(&["allow", &id]);
    assert_eq!(w.until(&id, "failed")["task"]["agent"], "claudeCode", "the request itself still says FAIL");
}

#[test]
fn a_folder_without_git_changes_only_on_accept() {
    let w = World::new("plain");
    w.ready();
    let id = w.finished("WRITE a.txt two\nWRITE new.txt new\nWRITE .env KEY=1");
    assert_eq!(w.text("a.txt"), "one\n");
    let review = w.json(&["diff", &id, "--json"]);
    assert!(review["warnings"].to_string().contains(".env"));
    assert_eq!(w.accept(&id, review["token"].as_str().unwrap()).code, 0);
    assert_eq!((w.text("a.txt").as_str(), w.text("new.txt").as_str(), w.text(".env").as_str()), ("two\n", "new\n", ""));
    w.ok(&["undo", &id, "--yes"]);
    assert_eq!((w.text("a.txt").as_str(), w.project.join("new.txt").exists()), ("one\n", false));
    std::fs::write(w.project.join("a.txt"), "mine\n").unwrap();
    let review = w.json(&["diff", &id, "--json"]);
    assert!(review["warnings"].to_string().contains("not possible yet"));
    assert_eq!(w.accept(&id, review["token"].as_str().unwrap()).code, 1);
    assert_eq!(w.text("a.txt"), "mine\n");
}

#[test]
fn a_second_agent_asks_about_sharing_and_limits_are_kept() {
    let w = World::git("share");
    w.ok(&["settings", "slots", "2"]);
    let first = w.begin("SLEEP 4000", &[]);
    w.until(&first, "running");
    let second = w.ok(&["run", "-d", "SAY second"]);
    assert!(w.show(&second)["task"]["waiting"].as_str().unwrap().contains("progress"));
    w.ok(&["allow", &second]);
    w.until(&second, "awaitingReview");
    w.ok(&["remember", "Use tabs"]);
    w.ok(&["attach", &second, "a.txt"]);
    let check = w.ok(&["check", &second, "-a", "claude"]);
    let check = check.lines().last().unwrap();
    w.until(check, "awaitingReview");
    assert_eq!(w.run(&["settings", "slots", "99"]).code, 1);
    assert!(w.ok(&["usage"]).contains("no reading yet"));
    assert_eq!(w.run(&["show", &second, "--plan"]).code, 64);
}

#[test]
fn the_small_commands_work() {
    let w = World::git("small");
    assert!(w.ok(&["version"]).starts_with("delegate ") && w.ok(&["--help"]).contains("Exit codes"));
    assert_eq!(w.json(&["agents", "--json"]).as_array().unwrap().len(), 2);
    let mut piped = w.command(&["run", "-", "-d"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    std::io::Write::write_all(&mut piped.stdin.take().unwrap(), b"SAY from a pipe\n").unwrap();
    let id = String::from_utf8(piped.wait_with_output().unwrap().stdout).unwrap().trim().to_string();
    w.ok(&["allow", &id]);
    assert!(w.ok(&["logs", &id, "-f"]).contains("from a pipe"));
    w.until(&id, "awaitingReview");
    w.ok(&["fresh", &id, "SAY again"]);
    assert_eq!(w.until(&id, "awaitingReview")["summary"], "resumed=false");
    assert!(w.ok(&["logs", &id]).contains("again"));
    let listed = w.json(&["list", "--json"]);
    assert!(listed[0]["updatedAt"].as_str().unwrap().ends_with('Z'));
    w.ok(&["archive", &id]);
    assert_eq!(w.json(&["ls", "--all", "--json"]), serde_json::json!([]));
    assert_eq!(w.run(&["show", &id]).code, 1);
    let folder = w.root.join("home/.local/bin");
    w.ok(&["install"]);
    assert!(folder.join(format!("delegate{}", std::env::consts::EXE_SUFFIX)).exists());
    w.ok(&["install", "--force"]);
}

/// Requests that only the full screen sends.
#[test]
fn the_screen_can_change_a_task() {
    use delegate::{client::Client, protocol::*};
    let world = World::git("screen");
    let id = world.finished("WRITE a.txt two");
    let long: uuid::Uuid = world.show(&id)["task"]["id"].as_str().unwrap().parse().unwrap();
    let client = Client { root: world.root.join("data") };
    for request in [Request::SetModel { id: long, model: "fast".into() }, Request::SetEffort { id: long, effort: "low".into() }, Request::SetAccess { id: long, access: Access::ReadOnly }, Request::Rename { id: long, title: "Renamed".into() }] {
        client.change(&request, 30).unwrap();
    }
    let detail = client.detail(long).unwrap();
    assert_eq!((detail.task.title.as_str(), detail.model.as_deref(), detail.effort.as_deref(), detail.access_mode), ("Renamed", Some("fast"), Some("low"), Some(Access::ReadOnly)));
    assert!(!client.text(&Request::ReleaseNotes {}).unwrap().1.is_empty());
    let asked = world.begin("ASK", &[]);
    let shown = world.until(&asked, "awaitingInput");
    let asked: uuid::Uuid = shown["task"]["id"].as_str().unwrap().parse().unwrap();
    let token = client.detail(asked).unwrap().question_token.unwrap();
    client.change(&Request::Answer { id: asked, token: token.clone(), answers: vec![Answer { question_id: "q".into(), option_ids: vec!["a".into()], text: String::new() }] }, 30).unwrap();
    assert!(client.change(&Request::Answer { id: asked, token, answers: vec![] }, 30).is_err(), "answered twice");
    assert!(client.change(&Request::Delete { id: long }, 30).unwrap().starts_with("Deleted."));
    assert!(client.detail(long).is_err());
}

#[test]
fn projects_hold_tasks_instructions_and_notes() {
    let w = World::git("projects");
    // Two without a folder can stand side by side, and neither catches work from a folder.
    for name in ["Ideas", "Errands"] { w.ok(&["project", "new", name]); }
    let first = w.finished("SAY hello");
    assert_eq!(w.show(&first)["task"]["project"], "project");
    w.ok(&["project", "instructions", "Ideas", "SAY be kind"]);
    let id = w.ok(&["run", "-d", "-p", "ideas", "WRITE note.txt x"]);
    w.until(&id, "awaitingReview");
    let shown = w.show(&id);
    assert_eq!(shown["task"]["project"], "Ideas");
    assert!(!w.project.join("note.txt").exists() && Path::new(shown["workspace"].as_str().unwrap()).join("note.txt").exists());
    let said = |id: &str, text: &str| w.ok(&["logs", id]).lines().filter(|l| l.trim() == text).count();
    assert_eq!(said(&id, "be kind"), 1);

    // A session hears them again only when they changed.
    let again = |id: &str| { let before = said(id, "more"); w.ok(&["send", id, "SAY more"]); wait_for("next turn", || said(id, "more") > before && w.show(id)["task"]["execution"] == "awaitingReview"); };
    again(&id);
    assert_eq!((said(&id, "be kind"), said(&id, "more")), (1, 1));
    w.ok(&["project", "instructions", "Ideas", "SAY be brief"]);
    again(&id);
    assert_eq!((said(&id, "be kind"), said(&id, "be brief")), (1, 1));

    // What cannot be saved is refused in words.
    let refused = |args: &[&str], why: &str| {
        let mut ran = w.run(args);
        // A task whose folder is being made says so first.
        while ran.err.contains("still working on this task's files") { std::thread::sleep(Duration::from_millis(50)); ran = w.run(args); } assert!(ran.code != 0 && ran.err.contains(why), "{args:?}: {}{}", ran.out, ran.err); };
    let folder = w.project.to_str().unwrap();
    refused(&["project", "new", "Copy", folder], "already uses this folder");
    refused(&["project", "new", "Gone", "nowhere"], "not available");
    refused(&["project", "new", "Home", w.root.join("home").to_str().unwrap()], "home folder");
    refused(&["project", "new", &"x".repeat(121)], "120 characters");
    refused(&["project", "instructions", "Ideas", &"x".repeat(4_001)], "1 character too long");
    std::fs::create_dir(w.project.join("part")).unwrap();
    refused(&["project", "new", "Part", "part"], "part of the git project");
    w.ok(&["project", "new", "ideas"]);
    refused(&["run", "-p", "Ideas", "x y"], "2 projects are called");

    // Moving and removing leave files and tasks alone, but not while an agent works there.
    let slow = w.begin("SLEEP 3000", &[]);
    refused(&["project", "move", &slow, "Errands"], "Stop the agent");
    refused(&["project", "remove", "project", "--yes"], "Stop the agents");
    w.until(&slow, "awaitingReview");
    w.ok(&["project", "move", &first, "Errands"]);
    assert_eq!(w.show(&first)["task"]["project"], "Errands");
    assert_eq!(w.run(&["project", "remove", "Errands"]).code, 64);
    assert!(w.ok(&["project", "remove", "Errands", "--yes"]).contains("1 task kept"));
    assert!(w.show(&first)["task"]["project"].is_null() && w.project.join("a.txt").exists());
    w.ok(&["project", "remove", "project", "--yes"]);
    let back = w.finished("SAY back");
    assert_eq!(w.show(&back)["task"]["project"], "project", "a new task in the folder adds it again");
    let listed = w.json(&["projects", "--json"]);
    assert!(listed.as_array().unwrap().iter().any(|p| p["name"] == "Ideas" && p["path"].is_null()));
}

#[test]
fn a_used_up_limit_continues_by_itself() {
    let w = World::git("limit");
    // The file is in the task's own folder, the only place an agent may write.
    let id = w.begin("LIMIT spent 2\nSAY hello", &[]);
    wait_for("the first wait", || w.show(&id)["task"]["activity"].as_str().is_some_and(|a| a.contains("limit is used up")));
    assert_eq!(w.show(&id)["task"]["execution"], "queued", "it does not ask for the person");
    let done = w.until(&id, "awaitingReview");
    assert_eq!(done["summary"], "resumed=true", "the same session goes on");

    // A long wait can be cut short, or stopped.
    let id = w.begin("LIMIT spent 5000", &[]);
    wait_for("the wait", || w.show(&id)["task"]["activity"].as_str().is_some_and(|a| a.contains("1h")));
    w.ok(&["stop", &id]);
    w.until(&id, "interrupted");

    // Codex gives no time, so it looks again after half an hour, or when told to.
    let id = w.begin("LIMIT spent 0", &["-a", "codex"]);
    wait_for("the wait", || w.show(&id)["task"]["activity"].as_str().is_some_and(|a| a.contains("Codex's limit is used up")));
    w.ok(&["start", &id]);
    w.until(&id, "awaitingReview");

    w.ok(&["settings", "limit", "switch"]);
    let id = w.begin("LIMIT spent 5000", &[]);
    let done = w.until(&id, "awaitingReview");
    assert_eq!(done["task"]["agent"], "codex");

    w.ok(&["settings", "limit", "ask"]);
    let id = w.begin("LIMIT spent 5000", &[]);
    w.until(&id, "failed");
}

#[test]
fn changes_are_seen_while_working_and_committed_after_accepting() {
    let w = World::git("commit");
    let id = w.begin("WRITE new.txt hello\nSLEEP 1500", &[]);
    wait_for("the change so far", || w.run(&["diff", &id, "--now"]).out.contains("+hello"));
    assert_eq!(w.show(&id)["task"]["execution"], "running");
    w.until(&id, "awaitingReview");
    assert!(w.run(&["commit", &id]).err.contains("Accept the change first"));
    let token = w.token(&id);
    assert_eq!(w.accept(&id, &token).code, 0);
    let folder = w.show(&id)["workspace"].as_str().unwrap().to_string();
    let log = || String::from_utf8(Command::new("git").args(["-C", &folder, "log", "--format=%s", "-2"]).output().unwrap().stdout).unwrap();
    let before = log();
    assert!(w.ok(&["commit", &id, "Say hello"]).contains("Committed"));
    assert_eq!(log().lines().next(), Some("Say hello"));
    assert_ne!(log(), before);
    assert!(w.run(&["commit", &id]).err.contains("already committed"));
    w.ok(&["undo", &id, "--yes"]);
    assert!(log().starts_with("Revert"));
}

#[test]
fn a_half_made_folder_does_not_block_a_task() {
    for w in [World::git("half"), { let w = World::new("half-copy"); w.ready(); w }] {
        let id = w.ok(&["run", "-d", "WRITE a.txt two"]);
        let left = w.root.join("data/work").join(format!("write-a-txt-two-{id}"));
        std::fs::create_dir_all(&left).unwrap();
        std::fs::write(left.join("half"), "").unwrap();
        w.ok(&["allow", &id]);
        assert_eq!(w.until(&id, "awaitingReview")["changedFiles"], serde_json::json!(["a.txt"]));
    }
}
