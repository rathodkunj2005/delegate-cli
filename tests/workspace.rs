//! The parts of the window: what fits, who gets the keys, and a real shell inside it.
use delegate::protocol::*;
use delegate::tui::{input::Key, link::Inbox, model::*, shell::Shell, view::render};
use portable_pty::CommandBuilder;
use serde_json::json;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use uuid::Uuid;

const FIRST: Uuid = Uuid::from_u128(1);

fn screen(width: usize, height: usize) -> Model {
    let task = |n: u128, title: &str, state: &str, project: u128| json!({ "id": Uuid::from_u128(n), "title": title, "state": state, "execution": "idle", "isPlanning": false, "agent": "claudeCode", "projectID": Uuid::from_u128(project), "updatedAt": delegate::util::now() });
    let project = |n: u128, name: &str| json!({ "id": Uuid::from_u128(n), "name": name, "path": format!("/home/me/{name}") });
    let board: Board = serde_json::from_value(json!({ "appVersion": "0.2.0", "tasks": [task(1, "Ship the page 日本語", "review", 1), task(2, "Write docs", "todo", 1), task(3, "Other work", "todo", 2)],
        "projects": [project(1, "site"), project(2, "api")], "agents": [{ "kind": "claudeCode", "status": "Ready", "usable": true }], "running": 0, "slots": 3, "access": "Project" })).unwrap();
    let mut model = Model::new("/home/me/site".into(), "/home/me".into());
    model.preferences.motion = false;
    model.handle(Event::Resize(width, height));
    model.handle(Event::Board(Box::new(board)));
    model
}
fn press(model: &mut Model, key: Key) -> Effects { model.handle(Event::Key(key)) }
fn text(model: &mut Model) -> String { render(model).text() }
fn change(files: usize) -> Box<Review> {
    let text: String = (0..files).map(|n| format!("diff --git a/f{n}.rs b/f{n}.rs\n--- a/f{n}.rs\n+++ b/f{n}.rs\n@@ -1 +1 @@\n-old 日本\n+new {}\n", "wide ".repeat(40))).collect();
    Box::new(Review { token: String::new(), text, is_diff: true, warnings: vec![], accept_effects: None })
}

#[test]
fn every_arrangement_fits_every_window() {
    for (w, h) in [(20, 8), (42, 12), (80, 24), (100, 30), (116, 18), (140, 40), (190, 44), (400, 90)] {
        for mask in 0..32 {
            let mut model = screen(w, h);
            (model.preferences.sidebar, model.preferences.changes, model.shell_open) = (mask & 1 > 0, mask & 2 > 0, mask & 4 > 0);
            if mask & 8 > 0 { model.go(Some(FIRST)); model.handle(Event::Changes(FIRST, Ok(change(20)))); }
            if mask & 16 > 0 { model.run("help", ""); }
            model.shell = Some(ShellView { lines: vec![delegate::tui::text::line("x".repeat(500), delegate::tui::text::PLAIN); 100], cursor: Some((2, 2)) });
            for focus in [Focus::Main, Focus::Sidebar, Focus::Changes, Focus::Shell] {
                model.focus = focus;
                let frame = render(&mut model);
                assert_eq!(frame.rows.len(), h, "{w}x{h} {mask} {focus:?}");
                for row in &frame.rows { assert!(row.width() <= w, "{w}x{h} {mask} {focus:?}: {}", row.text()); }
                assert!(frame.cursor.is_none_or(|(r, c)| r < h && c < w));
            }
        }
    }
}

#[test]
fn small_windows_look_as_before() {
    let mut model = screen(100, 30);
    assert!(!text(&mut model).contains("Projects"));
    press(&mut model, Key::Control('b'));
    assert!(model.toast.is_some() && model.focus == Focus::Main);
}

#[test]
fn the_sidebar_opens_tasks_and_projects_and_never_eats_a_message() {
    let mut model = screen(160, 40);
    let shown = text(&mut model);
    for part in ["Projects", "◆ site", "◆ api", "Other work"] { assert!(shown.contains(part), "no {part} in\n{shown}"); }
    press(&mut model, Key::Control('b'));
    assert_eq!((model.focus, model.side()), (Focus::Sidebar, Some(Side::Project(Some(FIRST)))));
    press(&mut model, Key::Down);
    press(&mut model, Key::Enter);
    assert_eq!((model.open, model.focus), (Some(FIRST), Focus::Main));
    press(&mut model, Key::Control('b'));
    press(&mut model, Key::Text("h".into()));
    assert_eq!((model.focus, model.editor.text().as_str()), (Focus::Main, "h"));
    press(&mut model, Key::Backspace);
    press(&mut model, Key::Control('b'));
    press(&mut model, Key::End);
    press(&mut model, Key::Up);
    let effects = press(&mut model, Key::Enter);
    assert!(effects.contains(&Effect::ChangeDirectory("/home/me/api".into())) && model.open.is_none());
    press(&mut model, Key::Control('b'));
    press(&mut model, Key::Control('b'));
    assert!(!text(&mut model).contains("◆ api"), "the second press puts it away");
}

#[test]
fn changes_follow_the_open_task_only() {
    let mut model = screen(190, 44);
    assert_eq!(model.followed(), None);
    model.go(Some(FIRST));
    press(&mut model, Key::Control('l'));
    assert_eq!(model.followed(), Some((FIRST, false)));
    assert!(text(&mut model).contains("Reading the files"));
    model.handle(Event::Changes(Uuid::from_u128(2), Ok(change(1))));
    assert!(model.changes.is_none(), "an answer about another task is dropped");
    model.handle(Event::Changes(FIRST, Ok(change(30))));
    assert!(text(&mut model).contains("f0.rs"));
    press(&mut model, Key::Text("n".into()));
    assert!(model.changes.as_ref().unwrap().scroll > 0 && model.editor.is_empty());
    let before = model.changes.as_ref().unwrap().scroll;
    model.handle(Event::Changes(FIRST, Ok(change(31))));
    assert_eq!(model.changes.as_ref().unwrap().scroll, before, "new changes do not move the page");
    model.go(None);
    assert_eq!((model.followed(), model.focus), (None, Focus::Main));
}

#[test]
fn publishing_needs_an_accepted_and_committed_change() {
    let mut model = screen(100, 30);
    model.go(Some(FIRST));
    let detail = |state: &str, location: Option<&str>| -> Box<Detail> { Box::new(serde_json::from_value(json!({ "task": { "id": FIRST, "title": "Ship", "state": state, "execution": "idle", "isPlanning": false, "agent": "claudeCode", "updatedAt": 1.0 }, "request": "x", "questions": [], "changedFiles": [], "branch": "delegate/ship", "workspace": "/w", "access": "Project", "queuedMessages": 0, "planReady": false, "acceptEffects": [], "feedPath": "/f", "location": location })).unwrap()) };
    model.handle(Event::Detail(detail("review", None)));
    assert!(model.run("push", "").is_empty() && model.toast.take().unwrap().text.contains("Accept"));
    let mut board = model.board.clone().unwrap();
    board.tasks[0].state = State::Done;
    model.handle(Event::Board(Box::new(board)));
    model.handle(Event::Detail(detail("done", Some("not committed"))));
    assert!(model.run("push", "").is_empty() && model.toast.take().unwrap().text.contains("/commit"));
    model.handle(Event::Detail(detail("done", None)));
    assert!(matches!(&model.run("pr", "Better title")[..], [Effect::Publish { pull: true, title, branch, .. }] if title == "Better title" && branch == "delegate/ship"));
}

// MARK: A real shell

fn shell(size: (usize, usize)) -> (Shell, Receiver<Event>, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    let (post, events) = channel();
    let mut command = CommandBuilder::new(if cfg!(windows) { "cmd.exe" } else { "/bin/sh" });
    if cfg!(windows) { command.arg("/Q"); }
    let shell = Shell::start(command, folder.path().to_str().unwrap(), size, Inbox(post)).unwrap();
    // What is typed before the prompt is echoed above it, and the first answer then shares the prompt's line.
    until("a prompt", || shows(&shell, if cfg!(windows) { ">" } else { "$" }));
    while events.recv_timeout(Duration::from_millis(100)).is_ok() { shell.view(); }
    (shell, events, folder)
}
fn shows(shell: &Shell, wanted: &str) -> bool { shell.view().lines.iter().any(|l| l.text().contains(wanted)) }
fn until(what: &str, mut test: impl FnMut() -> bool) { let started = Instant::now(); while !test() { assert!(started.elapsed() < Duration::from_secs(20), "{what}"); std::thread::sleep(Duration::from_millis(20)); } }

#[test]
fn a_shell_answers_resizes_and_ends() {
    let (mut shell, _events, _folder) = shell((10, 60));
    let sum = if cfg!(windows) { "set /a 40+2" } else { "echo $((40+2))" };
    shell.send(format!("{sum}\r").as_bytes());
    until("an answer", || shell.view().lines.iter().any(|l| l.text().trim_end().starts_with("42")));
    shell.resize((20, 90));
    assert_eq!(shell.view().lines.len(), 20);
    if cfg!(unix) { shell.send(b"stty size\r"); until("the new size", || shows(&shell, "20 90")); }
    // A paste arrives without its marks when the program did not ask for them, also when a mark is cut in two.
    shell.send(b"\x1b[200~echo pas");
    shell.send(b"ted\x1b[20");
    shell.send(b"1~\r");
    until("the paste", || shell.view().lines.iter().any(|l| l.text().trim_end() == "pasted"));
    shell.send(b"exit\r");
    until("the end", || shell.is_over());
}

#[test]
fn closing_leaves_no_process_behind() {
    let (mut shell, _events, folder) = shell((10, 60));
    let pid = shell.pid().unwrap();
    let mut child = None;
    if cfg!(unix) {
        shell.send(b"(trap '' HUP; sleep 300) & echo $! > child; sleep 300\r");
        until("the child", || { child = std::fs::read_to_string(folder.path().join("child")).ok().and_then(|t| t.trim().parse::<u32>().ok()); child.is_some() });
    } else {
        shell.send(b"ping -n 300 127.0.0.1\r");
        std::thread::sleep(Duration::from_secs(1));
    }
    drop(shell);
    until("the shell to end", || delegate::platform::identity(pid).is_none());
    if let Some(child) = child { until("its child to end", || delegate::platform::identity(child).is_none()); }
}

#[test]
fn a_flood_of_output_posts_few_events() {
    let (mut shell, events, _folder) = shell((10, 60));
    shell.send(if cfg!(windows) { b"for /L %i in (1,1,3000) do @echo line %i\r" } else { b"i=0; while [ $i -lt 20000 ]; do i=$((i+1)); echo line $i; done\r" });
    std::thread::sleep(Duration::from_millis(800));
    assert!(events.try_iter().count() <= 1, "nothing was drawn, so one event is enough");
    until("the last line", || shows(&shell, if cfg!(windows) { "line 3000" } else { "line 20000" }));
}
