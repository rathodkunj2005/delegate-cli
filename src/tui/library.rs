//! What the terminal offers from the person's folders: saved prompts, skills, models and file names.
use super::text::title;
use crate::git::Repo;
use crate::platform;
use crate::protocol::{Agent, MAXIMUM_PROMPT};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A prompt the person saved as a Markdown file. Files written for Claude Code and Codex work unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved { pub name: String, pub help: String, pub prompt: String, pub is_skill: bool }

fn description(lines: &[&str]) -> (String, usize) {
    let Some(end) = lines.iter().skip(1).position(|l| *l == "---").filter(|_| lines.first() == Some(&"---")).map(|n| n + 1) else { return (String::new(), 0) };
    let help = lines[1..end].iter().position(|l| l.starts_with("description:")).map(|n| {
        let same = lines[n + 1]["description:".len()..].trim_matches([' ', '"', '\'']);
        if ["", ">", "|", ">-", "|-"].contains(&same) { lines[n + 2..end].iter().take_while(|l| l.starts_with(' ')).map(|l| l.trim()).collect::<Vec<_>>().join(" ") } else { same.to_string() }
    });
    (help.unwrap_or_default(), end + 1)
}

fn short(text: &str, limit: usize) -> String { title(&text.chars().take(limit).collect::<String>()) }

impl Saved {
    /// The prompt has a place for words, so choosing it waits for them.
    pub fn needs_text(&self) -> bool { self.prompt.contains("$ARGUMENTS") || self.prompt.contains("$1") }

    /// A skill is a folder with instructions. Any agent can read and follow them, whichever tool they were written for.
    fn skill(folder: &Path, name: &str) -> Option<Saved> {
        let path = folder.join("SKILL.md");
        let mut data = Vec::new();
        std::fs::File::open(&path).ok()?.take(8_192).read_to_end(&mut data).ok()?;
        let text = String::from_utf8_lossy(&data).replace("\r\n", "\n");
        let (help, _) = description(&text.split('\n').collect::<Vec<_>>());
        Some(Saved { name: name.into(), help: short(&help, 200), prompt: format!("Use the “{name}” skill. Read {} first and follow it. Files it mentions are next to it.", path.display()), is_skill: true })
    }

    fn file(path: &Path, name: String) -> Option<Saved> {
        if std::fs::metadata(path).ok()?.len() > MAXIMUM_PROMPT as u64 { return None; }
        let text = std::fs::read_to_string(path).ok()?.replace("\r\n", "\n");
        let lines: Vec<&str> = text.split('\n').collect();
        let (help, start) = description(&lines);
        let prompt = lines[start.min(lines.len())..].join("\n").trim().to_string();
        (!prompt.is_empty()).then(|| Saved { name, help: short(if help.is_empty() { &prompt } else { &help }, if help.is_empty() { 80 } else { 200 }), prompt, is_skill: false })
    }

    /// Fills in $ARGUMENTS and $1 to $9. Words the prompt has no place for are added at the end.
    pub fn filled(&self, arguments: &str) -> String {
        let words = split(arguments);
        let (mut result, mut rest, mut used) = (String::new(), self.prompt.as_str(), 0);
        while let Some(at) = rest.find('$') {
            result += &rest[..at];
            let after = &rest[at + 1..];
            let digit = after.chars().next().and_then(|c| c.to_digit(10)).filter(|d| *d > 0 && !after[1..].starts_with(|c: char| c.is_ascii_digit())).map(|d| d as usize);
            if let Some(next) = after.strip_prefix("ARGUMENTS") { result += arguments; used = words.len().max(1); rest = next; }
            else if let Some(digit) = digit { result += words.get(digit - 1).map_or("", String::as_str); used = used.max(digit); rest = &after[1..]; }
            else { result.push('$'); rest = after; }
        }
        result += rest;
        let left = if used == 0 { arguments.to_string() } else { words.get(used..).unwrap_or_default().join(" ") };
        if left.is_empty() { result } else { format!("{result}\n\n{left}") }
    }
}

/// Splits the way a shell does, so a file dragged into the terminal arrives as one path.
pub fn split(text: &str) -> Vec<String> {
    let (mut words, mut current, mut open, mut quote, mut escaped) = (vec![], String::new(), false, None, false);
    for c in text.chars() {
        if escaped { current.push(c); escaped = false; }
        // On Windows a backslash separates folders.
        else if c == '\\' && quote != Some('\'') && !cfg!(windows) { escaped = true; open = true; }
        else if let Some(mark) = quote { if c == mark { quote = None; } else { current.push(c); } }
        else if (c == '"' || c == '\'') && !open { quote = Some(c); open = true; }
        else if c.is_whitespace() { if open { words.push(std::mem::take(&mut current)); open = false; } }
        else { current.push(c); open = true; }
    }
    if open { words.push(current); }
    words
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub commands: Vec<Saved>,
    /// Relative to `root`, where the agent starts.
    pub files: Vec<String>, pub root: Option<String>,
    codex: Vec<(String, String)>,
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    names.sort();
    names.truncate(300);
    names
}

/// review/security.md becomes /review:security, as in Claude Code.
fn prompts(folder: &Path, prefix: &str, depth: usize, found: &mut Vec<Saved>) {
    for name in names(folder) {
        let path = folder.join(&name);
        if let Some(stem) = name.strip_suffix(".md") { found.extend(Saved::file(&path, format!("{prefix}{stem}").to_lowercase())); }
        else if depth < 4 && path.is_dir() { prompts(&path, &format!("{prefix}{name}:"), depth + 1, found); }
    }
}

impl Library {
    /// The project's own commands win over personal ones, and Delegate's folders win over the agents' folders.
    pub fn load(directory: &str, home: &Path) -> Library {
        let folder = platform::resolve(Path::new(directory));
        let root = Repo::toplevel(&folder).map(|p| platform::resolve(&p)).unwrap_or(folder);
        let root = Some(root).filter(|r| !platform::resolve(home).starts_with(r));
        let bases: Vec<PathBuf> = root.iter().cloned().chain([home.to_path_buf()]).collect();
        let mut found = vec![];
        for base in &bases { for part in [".delegate", ".claude"] { prompts(&base.join(part).join("commands"), "", 0, &mut found); } }
        prompts(&home.join(".codex/prompts"), "", 0, &mut found);
        for base in &bases { for part in [".claude", ".agents", ".codex"] {
            let folder = base.join(part).join("skills");
            // Skills sit directly in the folder or one level down, as synced sets do.
            for name in names(&folder) {
                match Saved::skill(&folder.join(&name), &name.to_lowercase()) {
                    Some(skill) => found.push(skill),
                    None => found.extend(names(&folder.join(&name)).iter().filter_map(|n| Saved::skill(&folder.join(&name).join(n), &n.to_lowercase()))),
                }
            }
        } }
        let mut commands = BTreeMap::new();
        for saved in found { if !saved.name.contains(char::is_whitespace) { commands.entry(saved.name.clone()).or_insert(saved); } }
        let cache: serde_json::Value = std::fs::read(home.join(".codex/models_cache.json")).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        let codex = cache["models"].as_array().into_iter().flatten().filter(|m| m["visibility"] == "list").filter_map(|m| Some((title(m["slug"].as_str()?), title(m["description"].as_str().unwrap_or(""))))).collect();
        Library { commands: commands.into_values().collect(), files: root.as_deref().map(files).unwrap_or_default(), root: root.map(|r| r.to_string_lossy().into_owned()), codex }
    }

    pub fn models(&self, agent: Agent) -> Vec<(String, String)> {
        match agent {
            // Claude Code resolves these names to its newest model of each kind.
            Agent::ClaudeCode => [("opus", "Newest Opus"), ("sonnet", "Newest Sonnet"), ("haiku", "Newest Haiku, the fastest"), ("fable", "Newest Fable, if your account has it")].map(|(a, b)| (a.into(), b.into())).into(),
            Agent::Codex => self.codex.clone(),
            Agent::Acp => vec![],
        }
    }

    /// Names that start with the text first, then any path that contains it.
    pub fn matching(&self, text: &str) -> Vec<String> {
        const LIMIT: usize = 8;
        let wanted = text.to_lowercase();
        let (mut starts, mut contains): (Vec<&String>, Vec<&String>) = (vec![], vec![]);
        for path in &self.files {
            let lower = path.to_lowercase();
            let Some(at) = lower.find(&wanted) else { continue };
            if at == 0 || lower.as_bytes()[at - 1] == b'/' { starts.push(path); } else if contains.len() < LIMIT { contains.push(path); }
            if starts.len() >= LIMIT * 4 { break; }
        }
        if !wanted.is_empty() { starts.sort_by_key(|p| p.len()); }
        starts.into_iter().chain(contains).take(LIMIT).cloned().collect()
    }
}

/// Only git checkouts: listing an arbitrary folder could walk the whole disk.
fn files(root: &Path) -> Vec<String> {
    let out = Command::new("git").arg("-C").arg(root).args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    out.ok().filter(|o| o.status.success()).map(|o| o.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()).take(20_000).map(|p| String::from_utf8_lossy(p).into_owned()).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_go_where_the_prompt_wants_them() {
        let saved = |prompt: &str| Saved { name: "x".into(), help: String::new(), prompt: prompt.into(), is_skill: false };
        assert_eq!(saved("Fix $1 in $2. $5.00 $x").filled("a \"b c\" d"), "Fix a in b c.  $x".replace(".  ", ". .00 "));
        assert_eq!(saved("Do: $ARGUMENTS").filled("a b"), "Do: a b");
        assert_eq!(saved("Do it").filled("now"), "Do it\n\nnow");
    }

    #[test]
    fn files_and_skills_become_commands() {
        let home = tempfile::tempdir().unwrap();
        let put = |path: &str, text: &str| { let path = home.path().join(path); std::fs::create_dir_all(path.parent().unwrap()).unwrap(); std::fs::write(path, text).unwrap(); };
        put(".claude/commands/review/security.md", "---\ndescription: \"Look hard\"\n---\nLook at $1");
        put("p/.delegate/commands/ship.md", "Mine");
        put(".claude/commands/ship.md", "Theirs");
        put(".agents/skills/set/tidy/SKILL.md", "---\nname: tidy\ndescription: >\n  Keeps\n  order\n---\nx");
        let library = Library::load(home.path().join("p").to_str().unwrap(), home.path());
        assert_eq!(library.commands.iter().map(|c| (c.name.as_str(), c.help.as_str(), c.is_skill)).collect::<Vec<_>>(), [("review:security", "Look hard", false), ("ship", "Mine", false), ("tidy", "Keeps order", true)]);
        assert!(library.commands[0].needs_text() && library.files.is_empty() && library.root.is_some());
        assert!(Library::load(home.path().to_str().unwrap(), home.path()).root.is_none());
    }

    #[test]
    fn file_names_that_start_with_the_text_come_first() {
        let library = Library { files: ["src/other_app.rs", "src/app.rs", "app/x.rs"].map(Into::into).into(), ..Library::default() };
        assert_eq!(library.matching("APP"), ["app/x.rs", "src/app.rs", "src/other_app.rs"]);
    }
}
