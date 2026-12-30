//! Stands in for Claude Code and Codex in tests. It does what the lines of its prompt say.
use std::io::{Read, Write};
use std::process::{Command, Stdio};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| arguments.iter().any(|x| x == a);
    if has("auth") { println!("{}", r#"{"loggedIn":true,"subscriptionType":"test"}"#); return; }
    if arguments.first().is_some_and(|a| a == "login") { println!("Logged in using ChatGPT"); return; }
    if has("wait-forever") { std::thread::sleep(std::time::Duration::from_secs(120)); return; }
    let codex = arguments.first().is_some_and(|a| a == "exec");
    let mut prompt = String::new();
    std::io::stdin().read_to_string(&mut prompt).unwrap();
    let after = |flag: &str| arguments.iter().position(|a| a == flag).and_then(|i| arguments.get(i + 1)).cloned();
    let session = after("--resume").or(after("resume")).or(after("--session-id")).unwrap_or_else(|| "codex-session".into());
    let say = |value: serde_json::Value| { println!("{value}"); std::io::stdout().flush().unwrap(); };
    let tell = |text: &str| if codex { say(serde_json::json!({ "type": "item.completed", "item": { "type": "agent_message", "text": text } })) } else { say(serde_json::json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": text }] } })) };
    if codex { say(serde_json::json!({ "type": "thread.started", "thread_id": session })); } else { say(serde_json::json!({ "type": "system", "subtype": "init", "session_id": session, "model": "fake" })); }
    let (mut status, mut summary, mut requests) = ("complete", format!("resumed={}", has("--resume") || has("resume")), vec![]);
    for line in prompt.lines() {
        let mut words = line.splitn(3, ' ');
        let (verb, first, rest) = (words.next().unwrap_or(""), words.next().unwrap_or(""), words.next().unwrap_or(""));
        match verb {
            "WRITE" => { let done = std::fs::write(first, format!("{rest}\n")); tell(&format!("write {first}: {}", if done.is_ok() { "worked" } else { "blocked" })); }
            "SAY" => tell(line.strip_prefix("SAY ").unwrap()),
            "SLEEP" => std::thread::sleep(std::time::Duration::from_millis(first.parse().unwrap())),
            "CHILD" => { let child = Command::new(std::env::current_exe().unwrap()).arg("wait-forever").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap(); std::fs::write(first, child.id().to_string()).unwrap(); }
            "DELEGATE" => { let out = Command::new(first).args(rest.split(' ')).output().unwrap(); tell(&format!("delegate said: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))); }
            "ASK" => { status = "needs_input"; requests.push(serde_json::json!({ "id": "q", "prompt": "Which one?", "options": [{ "id": "a", "label": "Apple", "detail": "" }], "allowsMultiple": false, "allowsCustomAnswer": true })); }
            // Fails the way a used-up plan does, until the file exists.
            "LIMIT" if !std::path::Path::new(first).exists() => {
                std::fs::write(first, "").unwrap();
                if codex {
                    say(serde_json::json!({ "type": "turn.failed", "error": { "message": "You've hit your usage limit. Try again later." } }));
                    std::process::exit(1);
                }
                let resets = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + rest.parse::<u64>().unwrap();
                say(serde_json::json!({ "type": "rate_limit_event", "rate_limit_info": { "status": "rejected", "resetsAt": resets } }));
                say(serde_json::json!({ "type": "result", "subtype": "success", "is_error": true, "result": "You've hit your limit · resets 3am" }));
                std::process::exit(1);
            }
            "FAIL" => { eprintln!("fake failure"); std::process::exit(3); }
            _ => {}
        }
    }
    if prompt.contains("Plan first.") { summary = "The plan".into(); }
    let report = serde_json::json!({ "status": status, "summary": summary, "questions": [], "input_requests": requests, "evidence": ["ran nothing"], "deliverables": [], "subtasks": [] });
    if codex { tell(&report.to_string()); say(serde_json::json!({ "type": "turn.completed" })); }
    else { say(serde_json::json!({ "type": "result", "subtype": "success", "is_error": false, "result": summary, "structured_output": report })); }
}
