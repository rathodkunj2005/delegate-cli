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
            let quiet = ["tasks", "new", "next", "plan", "all", "details", "find", "mention", "pets", "agent", "shell"].contains(&command.name);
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

// MARK: What each command and key asks for

fn opened(state: &str) -> Model {
    let mut model = screen(100, 30, vec![task(1, "Ship it", state, "idle", Some(1)), task(2, "Other", "todo", "idle", Some(2))]);
    model.go(Some(Uuid::from_u128(1)));
    let detail: Detail = serde_json::from_value(json!({ "task": task(1, "Ship it", state, "idle", Some(1)), "request": "ship", "summary": "Done.\n```sh\nmake\n```", "error": null, "questions": [], "planReady": false, "changedFiles": ["a.txt"], "acceptEffects": [], "sessionID": "s-1", "workspace": "/work/one", "model": "opus", "access": "Project", "queuedMessages": 0, "feedPath": "/none" })).expect("detail");
    model.handle(Event::Detail(Box::new(detail)));
    model
}

#[test]
fn slash_commands_on_a_task_send_the_right_request() {
    let id = Uuid::from_u128(1);
    type Check = fn(&Request, Uuid) -> bool;
    let table: Vec<(&str, Check)> = vec![
        ("/start", |r, i| matches!(r, Request::Retry { id } if *id == i)), ("/retry", |r, _| matches!(r, Request::Retry { .. })),
        ("/stop", |r, i| matches!(r, Request::Stop { id } if *id == i)), ("/archive", |r, _| matches!(r, Request::Archive { .. })),
        ("/switch codex use tabs", |r, _| matches!(r, Request::SwitchAgent { agent: Agent::Codex, note, .. } if note == "use tabs")),
        ("/fresh be brief", |r, _| matches!(r, Request::Fresh { note, .. } if note == "be brief")), ("/compact", |r, _| matches!(r, Request::Fresh { .. })),
        ("/rename New name", |r, _| matches!(r, Request::Rename { title, .. } if title == "New name")), ("/undo", |r, _| matches!(r, Request::Undo { .. })),
        ("/diff", |r, _| matches!(r, Request::Review { .. })), ("/accept", |r, _| matches!(r, Request::Review { .. })),
        ("/check", |r, _| matches!(r, Request::Check { agent: Agent::Codex, .. })), ("/attach 'my file.txt'", |r, _| matches!(r, Request::Attach { paths, .. } if paths[0].replace('\\', "/") == "/home/me/site/my file.txt")),
        ("/model haiku", |r, _| matches!(r, Request::SetModel { model, .. } if model == "haiku")), ("/effort low", |r, _| matches!(r, Request::SetEffort { effort, .. } if effort == "low")),
        ("/permissions read-only", |r, _| matches!(r, Request::SetAccess { access: Access::ReadOnly, .. })), ("/usage", |r, _| matches!(r, Request::Usage {})),
        ("/release-notes", |r, _| matches!(r, Request::ReleaseNotes {})), ("/remember Use tabs", |r, _| matches!(r, Request::Remember { text, .. } if text == "Use tabs")),
        ("/fork try rust", |r, i| matches!(r, Request::Create { new } if new.id != i && new.prompt.starts_with("try rust") && new.project_id == Some(Uuid::from_u128(1)))),
        ("/btw why?", |r, _| matches!(r, Request::Create { new } if new.access == Some(Access::ReadOnly) && new.title.as_deref() == Some("Question: why?"))),
        ("/loop 10m go on", |r, _| matches!(r, Request::Send { text, .. } if text == "go on")), ("/goal tests pass", |r, _| matches!(r, Request::Send { text, .. } if text.starts_with("Goal: tests pass"))),
        ("please fix", |r, _| matches!(r, Request::Send { text, .. } if text == "please fix")),
    ];
    for (line, check) in table {
        let mut model = opened("review");
        typed(&mut model, line);
        model.menu_index = 0;
        let effects = press(&mut model, Key::Enter);
        assert!(check(sent(&effects), id), "{line}: {effects:?}");
    }
    let mut model = opened("review");
    model.run("delete", "");
    assert!(matches!(sent(&press(&mut model, Key::Text("y".into()))), Request::Delete { .. }));
}

#[test]
fn slash_commands_on_the_list_start_the_right_work() {
    let created = |effects: &Effects| -> Vec<NewTask> { effects.iter().filter_map(|e| if let Effect::Send(Request::Create { new }, _) = e { Some(new.clone()) } else { None }).collect() };
    let enter = |line: &str| { let mut model = screen(100, 30, vec![]); typed(&mut model, line); let effects = press(&mut model, Key::Enter); (created(&effects), effects, model) };
    let both = enter("/both add a page").0;
    assert_eq!(both.iter().map(|t| t.agent).collect::<Vec<_>>(), [Agent::ClaudeCode, Agent::Codex]);
    let mut model = screen(100, 30, vec![]);
    let batch = created(&model.run("batch", "- one\n2. two\n[ ] three"));
    assert_eq!(batch.iter().map(|t| t.prompt.as_str()).collect::<Vec<_>>(), ["one", "two", "three"]);
    let (plan, _, model) = enter("/plan a cache");
    assert!(plan[0].plan_first && !model.plan_first);
    for prompt in catalog::PROMPTS {
        let line = format!("/{}{}", prompt.name, if prompt.needs_text { " the login" } else { " " });
        let (new, effects, _) = enter(&line);
        assert_eq!(new.len(), 1, "{line}: {effects:?}");
        assert!(new[0].title.as_deref().is_some_and(|t| t.starts_with(prompt.title)) && (new[0].access == Some(Access::ReadOnly)) == prompt.read_only, "{line}");
    }
    let (_, effects, _) = enter("!make test");
    assert!(effects.iter().any(|e| matches!(e, Effect::Visit(v) if v.waits && v.arguments.last().is_some_and(|a| a.contains("make test")))));
    assert!(enter("/etc/hosts is odd").0.len() == 1, "a path is a message");
}

#[test]
fn an_unconfirmed_task_is_sent_again_with_its_own_id() {
    let mut model = screen(100, 30, vec![]);
    typed(&mut model, "once");
    let effects = press(&mut model, Key::Enter);
    let Effect::Send(Request::Create { new }, purpose) = &effects[0] else { panic!() };
    model.handle(Event::Unconfirmed(new.clone(), purpose.clone()));
    let effects = model.run("recover", "");
    assert!(matches!(sent(&effects), Request::Create { new: again } if again.id == new.id));
}

#[test]
fn every_agent_command_hands_over_the_terminal() {
    for guest in catalog::GUESTS {
        for agent in guest.agents() {
            let mut model = opened("review");
            let effects = model.run_typed(guest.name, agent.key()).unwrap_or_default();
            let done = effects.iter().any(|e| matches!(e, Effect::Visit(v) if v.arguments[0] == agent.key()));
            // A command that needs a session of the other agent says so.
            assert!(done || model.toast.as_ref().is_some_and(|t| t.error), "/{} {}", guest.name, agent.key());
        }
    }
    let mut model = opened("review");
    let effects = model.run("terminal", "");
    assert!(matches!(&effects[0], Effect::Visit(v) if v.arguments == ["claude", "--resume", "s-1"] && v.directory == "/work/one"));
}

#[test]
fn copying_and_exporting_use_what_the_agent_said() {
    let mut model = opened("review");
    model.handle(Event::Feed(Uuid::from_u128(1), vec![Entry::new(Kind::Message, "", "First"), Entry::new(Kind::Message, "", "Second")]));
    assert!(matches!(&model.run("copy", "")[0], Effect::Copy(t) if t.starts_with("Done.")));
    assert!(matches!(&model.run("copy", "2")[0], Effect::Copy(t) if t == "First"));
    assert!(matches!(&model.run("copy", "code")[0], Effect::Copy(t) if t == "make\n"));
    assert!(matches!(&model.run("export", "out.md")[0], Effect::Export { path, text } if path.replace('\\', "/") == "/home/me/site/out.md" && text.contains("Second")));
}

#[test]
fn preferences_change_and_are_saved() {
    let mut model = screen(100, 30, vec![]);
    for (command, read) in [("vim", (|m| m.preferences.vim) as fn(&Model) -> bool), ("title", |m| m.preferences.title), ("pets", |m| m.preferences.cat)] {
        let before = read(&model);
        assert_eq!(model.run(command, ""), [Effect::Save]);
        assert_ne!(read(&model), before, "/{command}");
    }
    assert_eq!(model.run("theme", "forest"), [Effect::Save]);
    model.run("color", "default");
    assert_eq!((model.preferences.theme.as_str(), &model.preferences.accent), ("forest", &None));
    // A theme is shown while it is only being looked at.
    model.run("theme", "");
    press(&mut model, Key::Down);
    assert_ne!(model.paint().theme.name, "forest");
    press(&mut model, Key::Escape);
    assert_eq!(model.paint().theme.name, "forest");
    model.run("statusline", "");
    assert_eq!(press(&mut model, Key::Text(" ".into())), [Effect::Save]);
}

#[test]
fn keys_do_what_the_help_says() {
    let mut model = screen(100, 30, vec![task(1, "Ship", "review", "idle", Some(1)), task(2, "Far", "todo", "idle", Some(2)), task(3, "Near", "todo", "idle", Some(1))]);
    let hidden = |m: &mut Model| render(m).text().contains("more in other projects");
    assert!(hidden(&mut model));
    press(&mut model, Key::Control('o'));
    assert!(!hidden(&mut model) && render(&mut model).text().contains("Far"));
    press(&mut model, Key::Control('o'));
    press(&mut model, Key::Tab);
    assert_eq!(model.agent, Some(Agent::Codex));
    press(&mut model, Key::ShiftTab);
    assert!(model.plan_first && render(&mut model).text().contains("plan first"));
    typed(&mut model, "draft");
    press(&mut model, Key::Newline);
    typed(&mut model, "two");
    assert_eq!(model.editor.text(), "draft\ntwo");
    assert!(matches!(&press(&mut model, Key::Control('g'))[0], Effect::EditMessage(t) if t == "draft\ntwo"));
    press(&mut model, Key::Control('y'));
    assert_eq!(model.open, Some(Uuid::from_u128(1)));
    press(&mut model, Key::Escape);
    assert_eq!((model.open, model.editor.text().as_str()), (None, "draft\ntwo"), "the draft waits on the list");
    press(&mut model, Key::Control('c'));
    press(&mut model, Key::Down);
    press(&mut model, Key::Enter);
    assert_eq!(model.open, Some(Uuid::from_u128(3)));
    press(&mut model, Key::Escape);
    press(&mut model, Key::Control('f'));
    typed(&mut model, "ship");
    press(&mut model, Key::Enter);
    assert_eq!(model.open, Some(Uuid::from_u128(1)));
    press(&mut model, Key::Escape);
    typed(&mut model, "?");
    assert!(matches!(model.overlay, Some(Overlay::Info { .. })));
    press(&mut model, Key::Escape);
    assert!(!press(&mut model, Key::Control('c')).contains(&Effect::Quit));
    assert!(press(&mut model, Key::Control('c')).contains(&Effect::Quit));
    assert!(press(&mut model, Key::Control('d')).contains(&Effect::Quit));
}

#[test]
fn questions_are_answered_by_number_or_in_words() {
    let ask = || {
        let mut model = opened("inProgress");
        let mut detail = model.detail.clone().expect("detail");
        detail.questions = serde_json::from_value(json!([{ "id": "q", "prompt": "Which?", "options": [{ "id": "a", "label": "Apple", "detail": "" }, { "id": "b", "label": "Pear", "detail": "" }], "allowsMultiple": false, "allowsCustomAnswer": true }])).expect("question");
        detail.question_token = Some("t".into());
        model.handle(Event::Detail(Box::new(detail)));
        model
    };
    let mut model = ask();
    assert!(render(&mut model).text().contains("2. Pear"));
    assert!(matches!(sent(&press(&mut model, Key::Text("2".into()))), Request::Answer { answers, token, .. } if token == "t" && answers[0].option_ids == ["b"]));
    let mut model = ask();
    typed(&mut model, "a plum");
    assert!(matches!(sent(&press(&mut model, Key::Enter)), Request::Answer { answers, .. } if answers[0].text == "a plum" && answers[0].option_ids.is_empty()));
}

#[test]
fn a_question_about_access_can_wait_and_comes_back() {
    let mut model = screen(100, 30, vec![task(1, "Ship", "inProgress", "queued", Some(1))]);
    let mut new = model.board.clone().expect("board");
    new.approval = Some(serde_json::from_value(json!({ "id": Uuid::from_u128(7), "taskID": Uuid::from_u128(1), "taskTitle": "Ship", "agent": "claudeCode", "access": "Project", "writes": "the task folder", "gaps": ["It can read anything"] })).expect("approval"));
    model.handle(Event::Board(Box::new(new)));
    assert!(render(&mut model).text().contains("Claude Code will run with"));
    press(&mut model, Key::Escape);
    assert!(!render(&mut model).text().contains("Claude Code will run with"));
    model.go(Some(Uuid::from_u128(1)));
    assert!(matches!(sent(&press(&mut model, Key::Text("y".into()))), Request::Approval { allow: true, .. }));
}

#[test]
fn a_return_visit_says_what_changed() {
    let mut model = Model::new("/home/me/site".into(), "/home/me".into());
    model.handle(Event::Resize(140, 30));
    model.previous_visit = Some(now() - 8_000.0);
    model.handle(Event::Board(Box::new(board(vec![task(1, "Ship", "review", "idle", Some(1)), task(2, "Far", "review", "idle", Some(2))]))));
    let text = render(&mut model).text();
    assert!(text.contains("SINCE LAST VISIT  2 tasks changed") && text.contains("api · Claude Code"), "{text}");
    model.run("reviews", "");
    let review = Review { text: "+++ b/x\n@@ -0,0 +1 @@\n+hello\n".into(), is_diff: true, warnings: vec![], token: "t".into(), accept_effects: None };
    let first = model.open.expect("open");
    model.handle(Event::Reply(Reply::Review { review }, Purpose::QueueReview(first)));
    assert!(render(&mut model).text().contains("REVIEW ORDER"));
    press(&mut model, Key::Text("r".into()));
    typed(&mut model, "shorter");
    assert!(matches!(sent(&press(&mut model, Key::Enter)), Request::Send { text, .. } if text == "shorter"));
    let effects = model.handle(Event::Reply(Reply::Done { message: "Sent.".into() }, Purpose::Revision(first, "shorter".into())));
    assert!(matches!(sent(&effects), Request::Review { id } if *id != first), "the next change follows");
}

#[test]
fn history_files_and_pages_are_in_reach() {
    let mut model = screen(80, 24, vec![]);
    model.preferences.remember("an earlier task");
    press(&mut model, Key::Control('r'));
    press(&mut model, Key::Enter);
    assert_eq!(model.editor.text(), "an earlier task");
    press(&mut model, Key::Control('c'));
    model.library.files = vec!["src/main.rs".into(), "README.md".into()];
    typed(&mut model, "see @main");
    press(&mut model, Key::Enter);
    assert_eq!(model.editor.text(), "see @src/main.rs ");
    let mut model = opened("review");
    model.handle(Event::Feed(Uuid::from_u128(1), (0..60).map(|n| Entry::new(Kind::Message, "", format!("Reply {n}"))).collect()));
    assert!(render(&mut model).text().contains("Reply 59"));
    press(&mut model, Key::PageUp);
    let text = render(&mut model).text();
    assert!(!text.contains("Reply 59") && text.contains("end newest output"), "{text}");
    press(&mut model, Key::End);
    assert!(render(&mut model).text().contains("Reply 59"));
    assert_eq!(delegate::tui::theme::Depth::detect(|n| (n == "NO_COLOR").then(|| "1".into())).name(), "no colors");
}

#[test]
fn the_opening_plays_once_and_never_holds_up_typing() {
    let fresh = || { let mut model = screen(100, 30, vec![task(1, "Ship", "review", "idle", Some(1))]); model.depth = delegate::tui::theme::Depth::Full; model.preferences.motion = true; model.begin_intro(); model };
    let mut model = fresh();
    let mut frames = 0;
    while model.intro.is_some() {
        let frame = render(&mut model);
        assert!(frame.rows.len() == 30 && frame.rows.iter().all(|r| width(&r.text()) <= 100), "frame {frames}");
        assert!(frame.text().contains("What should get done?"), "the message box stays in reach");
        model.handle(Event::Intro);
        frames += 1;
    }
    assert_eq!(frames, delegate::tui::intro::FRAMES);
    assert!(render(&mut model).text().contains("Ship"));
    let mut model = fresh();
    model.handle(Event::Key(Key::Reply("11;rgb:0000/0000/0000".into())));
    assert!(model.intro.is_some());
    typed(&mut model, "f");
    assert!(model.intro.is_none() && model.editor.text() == "f" && render(&mut model).text().contains("Ship"));
    model.preferences.intro = false;
    model.begin_intro();
    assert!(model.intro.is_none());
}

#[test]
fn a_project_can_be_entered_made_and_left() {
    let mut model = screen(100, 30, vec![task(1, "Ship", "todo", "idle", Some(1)), task(2, "Serve", "todo", "idle", Some(2))]);
    let mut new = board(vec![task(1, "Ship", "todo", "idle", Some(1)), task(3, "Think", "todo", "idle", Some(3))]);
    new.projects.push(Project { id: Uuid::from_u128(3), name: "Ideas".into(), path: String::new() });
    model.handle(Event::Board(Box::new(new.clone())));
    model.run("projects", "");
    assert!(render(&mut model).text().contains("no folder"));
    typed(&mut model, "ideas");
    press(&mut model, Key::Enter);
    let text = render(&mut model).text();
    assert!(text.contains("◆ Delegate  Ideas") && text.contains("Think") && !text.contains("Ship"), "{text}");
    typed(&mut model, "write a poem");
    let effects = press(&mut model, Key::Enter);
    assert!(matches!(sent(&effects), Request::Create { new } if new.project_id == Some(Uuid::from_u128(3))));
    model.in_flight = None;
    // Moving to a folder leaves the chosen project.
    model.handle(Event::Directory("/home/me/site".into()));
    assert_eq!((model.pinned, model.project.as_ref().map(|p| p.name.as_str())), (None, Some("site")));

    let effects = model.run("project", "new Big plan ~/plan");
    let Request::SaveProject { id, name, path, .. } = sent(&effects) else { panic!("{effects:?}") };
    assert_eq!((name.as_deref(), path.as_ref().map(|p| p.replace('\\', "/")).as_deref()), (Some("Big plan"), Some("/home/me/plan")));
    let id = *id;
    model.handle(Event::Reply(Reply::Done { message: "Added.".into() }, Purpose::Project(id)));
    new.projects.push(Project { id, name: "Big plan".into(), path: "/home/me/plan".into() });
    let effects = model.handle(Event::Board(Box::new(new)));
    assert!(effects.contains(&Effect::ChangeDirectory("/home/me/plan".into())) && model.pinned == Some(id));

    model.run("project", "remove");
    assert!(press(&mut model, Key::Enter).is_empty(), "only y removes");
    let effects = press(&mut model, Key::Text("y".into()));
    assert!(matches!(sent(&effects), Request::RemoveProject { id: gone } if *gone == id));
}
