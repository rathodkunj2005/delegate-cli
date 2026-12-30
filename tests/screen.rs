//! Draws whole screens into memory and checks what a person would see. No terminal and no service are needed.
use delegate::protocol::*;
use delegate::stream::{Entry, Kind};
use delegate::tui::{app::Painter, catalog, input::Key, model::*, text::width, theme::Paint, view::render};
use delegate::util::now;
use serde_json::json;
use uuid::Uuid;

fn task(n: u128, title: &str, state: &str, execution: &str, project: Option<u128>) -> serde_json::Value {
    json!({ "id": Uuid::from_u128(n), "title": title, "state": state, "execution": execution, "isPlanning": false, "agent": "claudeCode", "project": project.map(|p| if p == 1 { "site" } else { "api" }), "projectID": project.map(Uuid::from_u128), "updatedAt": now() - 7_200.0 })
}

fn board(tasks: Vec<serde_json::Value>) -> Board {
    serde_json::from_value(json!({ "appVersion": "0.2.0", "tasks": tasks, "projects": [{ "id": Uuid::from_u128(1), "name": "site", "path": "/home/me/site" }, { "id": Uuid::from_u128(2), "name": "api", "path": "/home/me/api" }],
        "agents": [{ "kind": "claudeCode", "status": "Ready", "usable": true, "model": "claude-opus-5-6" }, { "kind": "codex", "status": "Ready", "usable": true }], "running": 0, "slots": 4, "access": "Project" })).expect("board")
}

fn screen(width: usize, height: usize, tasks: Vec<serde_json::Value>) -> Model {
    let mut model = Model::new("/home/me/site".into(), "/home/me".into());
    model.preferences.motion = false;
    model.handle(Event::Resize(width, height));
    model.handle(Event::Board(Box::new(board(tasks))));
    model
}
fn typed(model: &mut Model, text: &str) -> Effects { let mut effects = vec![]; for c in text.chars() { effects = model.handle(Event::Key(Key::Text(c.to_string()))); } effects }
fn press(model: &mut Model, key: Key) -> Effects { model.handle(Event::Key(key)) }
fn sent(effects: &Effects) -> &Request { effects.iter().find_map(|e| if let Effect::Send(r, _) = e { Some(r) } else { None }).expect("a request") }

#[test]
fn every_command_of_the_app_has_an_answer_here() {
    let names: serde_json::Value = serde_json::from_str(include_str!("catalog.json")).expect("names");
    for (kind, list) in names.as_object().expect("lists").iter().filter(|l| l.1.is_array()) {
        for name in list.as_array().expect("names").iter().filter_map(|n| n.as_str()) {
            let target = catalog::alias(name).unwrap_or(name);
            let found = catalog::command(target).is_some() || catalog::prompt(target).is_some() || catalog::guest(target).is_some() || catalog::EXPLAINED.iter().any(|e| e.0 == target);
            assert!(found, "/{name} from {kind} does nothing");
        }
    }
}

#[test]
fn every_command_runs_on_both_pages_without_a_dead_end() {
    for command in catalog::COMMANDS.iter().filter(|c| c.name != "quit") {
        for open in [false, true] {
            let mut model = screen(100, 30, vec![task(9, "Fix it", "review", "idle", Some(1))]);
            if open { model.go(Some(Uuid::from_u128(9))); }
            let effects = model.run(command.name, if command.needs_text { "abc def" } else { "" });
            let quiet = ["tasks", "new", "next", "plan", "all", "details", "find", "mention", "pets", "agent"].contains(&command.name);
            assert!(quiet || !effects.is_empty() || model.toast.is_some() || model.overlay.is_some() || !model.editor.is_empty(), "/{} says nothing (task open: {open})", command.name);
            render(&mut model);
        }
    }
}

#[test]
fn the_list_looks_like_delegate() {
    let mut model = screen(100, 24, vec![task(1, "Ship the page", "review", "idle", Some(1)), task(2, "Write docs", "todo", "idle", Some(1)), task(3, "Old", "done", "idle", Some(1)), task(4, "Elsewhere", "todo", "idle", Some(2))]);
    let text = render(&mut model).text();
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[0].starts_with(" ◆ Delegate  ~/site"), "{text}");
    for part in ["   Review  1", " ❯ ✓ Ship the page", "   Ready  1", "   ○ Write docs", "   Done  1", "   · Old", "   1 more in other projects · ctrl+o to show", "│ › What should get done?", " Claude Code · claude-opus-5-6 · Project"] { assert!(text.contains(part), "no “{part}” in\n{text}"); }
    assert!(rows.iter().any(|r| r.contains("Ship the page") && r.ends_with(" · 2h")), "{text}");
    assert_eq!(rows.len(), 24);
}

#[test]
fn every_page_fits_every_window() {
    for (w, h) in [(20, 8), (42, 12), (80, 24), (100, 30), (140, 40), (200, 60)] {
        for step in 0..9 {
            let mut model = screen(w, h, vec![task(1, "Ein langer Titel 日本語 🎉 ".repeat(6).trim(), "review", "idle", Some(1)), task(2, "Run", "inProgress", "running", Some(2))]);
            match step {
                1 => { model.run("help", ""); }
                2 => { typed(&mut model, "/"); }
                3 => { model.pick(List::Theme, ""); }
                4 => { typed(&mut model, &"many words 日本 ".repeat(30)); }
                5 => { model.go(Some(Uuid::from_u128(1))); model.handle(Event::Feed(Uuid::from_u128(1), vec![Entry::new(Kind::Person, "", "do\n```rust\nlet a = 1;\n```"), Entry::new(Kind::Tool, "Run: ls", ""), Entry::new(Kind::Message, "", "| a | b |\n|---|---|\n| 1 | 2 |")])); }
                6 => { model.run("doctor", ""); }
                7 => { model.run("reviews", ""); let id = Uuid::from_u128(1); let review = Review { text: "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n".into(), is_diff: true, warnings: vec!["careful".into()], token: "t".into(), accept_effects: None }; model.handle(Event::Reply(Reply::Review { review }, Purpose::QueueReview(id))); }
                8 => { model.run("delete", ""); model.fail("Something went wrong with a very long explanation that needs more than one row to be read"); }
                _ => {}
            }
            let frame = render(&mut model);
            assert!(frame.rows.len() <= h, "{} rows at {w}x{h}, step {step}", frame.rows.len());
            for row in &frame.rows { assert!(width(&row.text()) <= w, "too wide at {w}x{h}, step {step}: {}", row.text()); }
            if let Some((r, c)) = frame.cursor { assert!(r < h && c < w, "cursor {r},{c} at {w}x{h}"); }
        }
    }
}

#[test]
fn typing_a_task_sends_it_once_and_opens_it() {
    let mut model = screen(80, 24, vec![]);
    typed(&mut model, "fix the tests");
    let effects = press(&mut model, Key::Enter);
    let Request::Create { new } = sent(&effects) else { panic!("{effects:?}") };
    assert_eq!((new.prompt.as_str(), new.agent, new.directory.as_deref()), ("fix the tests", Agent::ClaudeCode, Some("/home/me/site")));
    let id = new.id;
    typed(&mut model, "again");
    assert!(!press(&mut model, Key::Enter).iter().any(|e| matches!(e, Effect::Send(..))), "sent while one is pending");
    press(&mut model, Key::Control('c'));
    model.handle(Event::Reply(Reply::Done { message: String::new() }, Purpose::Create(id, "fix the tests".into())));
    assert_eq!(model.open, Some(id));
}

#[test]
fn a_failed_send_gives_the_words_back() {
    let mut model = screen(80, 24, vec![]);
    typed(&mut model, "fix it");
    let effects = press(&mut model, Key::Enter);
    let Effect::Send(_, purpose) = &effects[0] else { panic!() };
    model.handle(Event::Reply(Reply::failed("No."), purpose.clone()));
    assert_eq!(model.editor.text(), "fix it");
}

#[test]
fn accepting_needs_a_review_and_a_yes() {
    let id = Uuid::from_u128(1);
    let mut model = screen(100, 30, vec![task(1, "Ship", "review", "idle", Some(1))]);
    let effects = model.run("reviews", "");
    assert!(matches!(sent(&effects), Request::Review { .. }));
    let review = Review { text: "+++ b/x\n@@ -0,0 +1 @@\n+hello\n".into(), is_diff: true, warnings: vec![], token: "seen".into(), accept_effects: Some(vec!["Change 1 file".into()]) };
    model.handle(Event::Reply(Reply::Review { review }, Purpose::QueueReview(id)));
    assert!(press(&mut model, Key::Text("a".into())).is_empty());
    assert!(render(&mut model).text().contains("• Change 1 file"));
    let effects = press(&mut model, Key::Text("y".into()));
    assert!(matches!(sent(&effects), Request::Accept { token, .. } if token == "seen"));
}

#[test]
fn a_mistyped_command_is_not_sent_to_an_agent() {
    let mut model = screen(80, 24, vec![]);
    typed(&mut model, "/usgae");
    let effects = press(&mut model, Key::Enter);
    assert!(effects.is_empty());
    assert!(model.toast.as_ref().is_some_and(|t| t.text.contains("Did you mean /usage?")), "{:?}", model.toast);
}

#[test]
fn only_changed_rows_are_sent() {
    let mut model = screen(80, 24, vec![task(1, "Ship", "review", "idle", Some(1))]);
    let mut painter = Painter::default();
    let first = painter.update(render(&mut model), Paint::PLAIN, None);
    assert_eq!(painter.update(render(&mut model), Paint::PLAIN, None), "");
    typed(&mut model, "a");
    painter.update(render(&mut model), Paint::PLAIN, None);
    typed(&mut model, "b");
    let second = painter.update(render(&mut model), Paint::PLAIN, None);
    assert!(second.len() * 6 < first.len(), "{} of {} bytes", second.len(), first.len());
}
