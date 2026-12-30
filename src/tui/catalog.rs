//! Every name a person may type after a slash. Commands Claude Code and Codex document all resolve here: Delegate does the job
//! itself, hands it to an agent as a task, opens the agent's own command line on it, or says in one line why it does not apply.
use crate::protocol::Agent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place { Home, Task, Both }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group { Start, Steer, Review, Agents, Project, Screen }

impl Group {
    pub const ALL: [(Group, &str); 6] = [(Group::Start, "Start work"), (Group::Steer, "Steer a task"), (Group::Review, "Review and finish"), (Group::Agents, "Agents and limits"), (Group::Project, "Project knowledge"), (Group::Screen, "This terminal")];
}

pub struct Slash { pub name: &'static str, pub help: &'static str, pub place: Place, /** Choosing it from the menu waits for the rest of the line. */ pub needs_text: bool, pub group: Group }

const fn c(name: &'static str, help: &'static str, place: Place, needs_text: bool, group: Group) -> Slash { Slash { name, help, place, needs_text, group } }

pub const COMMANDS: &[Slash] = &[
    c("both", "Give one task to every agent and compare. Uses each one's limit", Place::Home, true, Group::Start),
    c("batch", "Start one task per line", Place::Home, true, Group::Start),
    c("plan", "Plan first: the agent proposes, you approve. /plan [task]", Place::Home, false, Group::Start),
    c("goal", "Work until something is true: /goal all tests pass", Place::Both, true, Group::Start),
    c("new", "Write a new task", Place::Both, false, Group::Start),
    c("next", "Go to the next task that needs you", Place::Both, false, Group::Steer),
    c("recover", "Retry unconfirmed submissions with their original IDs", Place::Both, false, Group::Steer),
    c("start", "Start or retry this task", Place::Task, false, Group::Steer),
    c("stop", "Stop the agent", Place::Task, false, Group::Steer),
    c("switch", "Continue with another agent: /switch codex [note]", Place::Task, false, Group::Steer),
    c("fresh", "Continue in a new session: /fresh [note]", Place::Task, false, Group::Steer),
    c("compact", "Free up context: a new session that gets the brief and the last report", Place::Task, false, Group::Steer),
    c("fork", "Try another direction in a separate task: /fork <what to do>", Place::Task, true, Group::Steer),
    c("btw", "Ask about this task without disturbing it: /btw <question>", Place::Task, true, Group::Steer),
    c("loop", "Repeat a message while this is open: /loop 10m <message>, /loop stop", Place::Task, true, Group::Steer),
    c("attach", "Give the agent files: /attach <path>", Place::Task, true, Group::Steer),
    c("mention", "Name a file in this project", Place::Both, false, Group::Steer),
    c("rename", "Give this task another name: /rename <name>", Place::Task, true, Group::Steer),
    c("archive", "Move this task to the archive", Place::Task, false, Group::Steer),
    c("delete", "Remove this task and its transcript for good", Place::Task, false, Group::Steer),
    c("reviews", "Go through every change that is ready", Place::Both, false, Group::Review),
    c("diff", "Show what changed", Place::Task, false, Group::Review),
    c("check", "Have another agent judge this change: /check codex", Place::Task, false, Group::Review),
    c("accept", "Review the change, then accept it", Place::Task, false, Group::Review),
    c("undo", "Put back the files that accepting changed", Place::Task, false, Group::Review),
    c("commit", "Commit an accepted change on its branch: /commit [message]", Place::Task, false, Group::Review),
    c("push", "Push this task's branch. Asks first", Place::Task, false, Group::Review),
    c("pr", "Push, then open a pull request with gh: /pr [title]. Asks first", Place::Task, false, Group::Review),
    c("recap", "What was asked, what happened and what is left", Place::Task, false, Group::Review),
    c("copy", "Copy the result, an earlier reply or its code: /copy, /copy 2, /copy code", Place::Task, false, Group::Review),
    c("export", "Save the transcript as Markdown: /export [file]", Place::Task, false, Group::Review),
    c("agent", "Choose the agent for new tasks", Place::Home, false, Group::Agents),
    c("model", "Choose the model", Place::Both, false, Group::Agents),
    c("effort", "How hard the agent thinks", Place::Both, false, Group::Agents),
    c("permissions", "What the agent may write to", Place::Both, false, Group::Agents),
    c("usage", "How much of each agent's limit is used", Place::Both, false, Group::Agents),
    c("status", "Agents, slots and what is waiting", Place::Both, false, Group::Agents),
    c("terminal", "Continue this session in the agent's own command line", Place::Task, false, Group::Agents),
    c("claude", "Open Claude Code here, then come back: /claude [prompt]", Place::Both, false, Group::Agents),
    c("codex", "Open Codex here, then come back: /codex [prompt]", Place::Both, false, Group::Agents),
    c("projects", "Go to a project, or make one", Place::Both, false, Group::Project),
    c("project", "Change this project: /project new <name> [folder], rename, folder, instructions, remove", Place::Both, false, Group::Project),
    c("move", "Put this task in another project: /move <project>", Place::Task, false, Group::Project),
    c("remember", "Tell every later task something about this project", Place::Both, true, Group::Project),
    c("memory", "Edit the instructions agents read in this project", Place::Both, false, Group::Project),
    c("skills", "Your skills and saved prompts. Each works with every agent", Place::Both, false, Group::Project),
    c("reload", "Read skills, saved prompts and file names again", Place::Both, false, Group::Project),
    c("cd", "Work in another folder: /cd <path>", Place::Home, true, Group::Project),
    c("pwd", "Show the folder new tasks start in", Place::Both, false, Group::Project),
    c("sidebar", "Show or hide the project list", Place::Both, false, Group::Screen),
    c("changes", "Show or hide what this task changed, next to it", Place::Task, false, Group::Screen),
    c("shell", "Open or close a terminal in this folder", Place::Both, false, Group::Screen),
    c("tasks", "Back to the task list", Place::Both, false, Group::Screen),
    c("resume", "Search every task and open one", Place::Both, false, Group::Screen),
    c("find", "Show only tasks that match: /find <text>", Place::Home, false, Group::Screen),
    c("all", "Show tasks from every project, or only this folder", Place::Home, false, Group::Screen),
    c("details", "Show or hide full tool output", Place::Task, false, Group::Screen),
    c("theme", "Choose the colors", Place::Both, false, Group::Screen),
    c("color", "Choose the accent color", Place::Both, false, Group::Screen),
    c("config", "Preferences for this terminal", Place::Both, false, Group::Screen),
    c("statusline", "Choose what the bottom line shows", Place::Both, false, Group::Screen),
    c("title", "Show or hide task counts in the window title", Place::Both, false, Group::Screen),
    c("vim", "Turn Vim keys on or off", Place::Both, false, Group::Screen),
    c("pets", "Show or hide the cat", Place::Both, false, Group::Screen),
    c("history", "Search what you typed before", Place::Both, false, Group::Screen),
    c("open", "Open this task's folder in your file manager", Place::Both, false, Group::Screen),
    c("release-notes", "What is new in Delegate", Place::Both, false, Group::Screen),
    c("doctor", "Check the background service, the agents and this terminal", Place::Both, false, Group::Screen),
    c("keys", "Keyboard shortcuts", Place::Both, false, Group::Screen),
    c("help", "Every command", Place::Both, false, Group::Screen),
    c("quit", "Leave. Agents keep working", Place::Both, false, Group::Screen),
];

pub fn command(name: &str) -> Option<&'static Slash> { COMMANDS.iter().find(|c| c.name == name) }

pub const ALIASES: &[(&str, &str)] = &[
    ("exit", "quit"), ("q", "quit"), ("retry", "start"), ("handoff", "switch"), ("rewind", "undo"), ("checkpoint", "undo"),
    ("cost", "usage"), ("stats", "usage"), ("clear", "new"), ("reset", "new"), ("continue", "resume"), ("agents", "tasks"),
    ("list-agents", "tasks"), ("subagents", "tasks"), ("bashes", "tasks"), ("ps", "tasks"), ("background", "tasks"), ("bg", "tasks"),
    ("side", "btw"), ("branch", "fork"), ("subtask", "fork"), ("app", "open"), ("desktop", "open"), ("settings", "config"),
    ("allowed-tools", "permissions"), ("approvals", "permissions"), ("cwd", "pwd"), ("changelog", "release-notes"), ("pet", "pets"), ("keybindings", "keys"),
    ("keymap", "keys"), ("add-dir", "attach"), ("memories", "memory"), ("code-review", "review"), ("ship:review", "review"), ("ship", "accept"),
    ("proactive", "loop"), ("checkup", "doctor"), ("presets", "skills"), ("reload-skills", "reload"), ("verbose", "details"), ("raw", "details"),
    ("focus", "details"), ("warnings", "details"),
];

pub fn alias(name: &str) -> Option<&'static str> { ALIASES.iter().find(|a| a.0 == name).map(|a| a.1) }

/// Claude Code and Codex commands with nothing to act on here. Typing one explains why.
pub const EXPLAINED: &[(&str, &str)] = &[
    ("worktree", "Every task in a git project already works in its own worktree."),
    ("daemon", "Delegate starts its background service by itself. /status shows it, and delegate shutdown closes it."),
    ("schedule", "Delegate does not schedule tasks here. Let your system's scheduler run delegate run, or repeat a message with /loop."),
    ("routines", "Delegate does not schedule tasks here. Let your system's scheduler run delegate run, or repeat a message with /loop."),
    ("workflows", "Workflows are only in the Mac app. /batch starts several tasks at once."),
    ("approve", "Agents here run inside the access you chose and do not ask for single commands. /permissions changes it."),
    ("tui", "Delegate has one screen mode, full screen."),
    ("scroll-speed", "Scrolling follows your terminal's own speed."),
    ("restart", "Leave with /quit and run delegate again. Agents keep working."),
    ("reload-plugins", "Agents read their plugins again at the start of every turn."),
    ("share", "Use /export to save the transcript, then share the file."),
    ("setup-default-sandbox", "Delegate sets the limits itself. The question before the first run says what is really enforced on this computer."),
    ("ultraplan", "Claude Code removed this command. /plan <task> plans first."),
    ("compact-mode", "Use /details to show or hide tool output."),
];

/// Work every agent can do from a good prompt, so it runs as a task you can review.
pub struct Prompt { pub name: &'static str, pub help: &'static str, pub title: &'static str, text: &'static str, pub read_only: bool, pub needs_text: bool }

pub const PROMPTS: &[Prompt] = &[
    Prompt { name: "review", help: "Find real bugs in your changes, a branch or a pull request", title: "Review changes", read_only: true, needs_text: false, text: "Review code for correctness. Review this if it names something: “{text}”. Otherwise review the uncommitted changes, and if there are none, the commits on this branch that are not on the default branch.\n{checkout}\nRead enough surrounding code to be sure. Report only problems that can really happen, most serious first. For each, give the file and line, the input or state that triggers it, and the wrong result. Leave out style. If there are no problems, say so. Change nothing." },
    Prompt { name: "security-review", help: "Look for security problems in your changes", title: "Security review", read_only: true, needs_text: false, text: "Review code for security problems that someone could really exploit. Review this if it names something: “{text}”. Otherwise review the uncommitted changes and the commits on this branch that are not on the default branch.\n{checkout}\nFollow untrusted input to where it is used. Look at injection, access checks, secrets, unsafe deserialization, path handling and data exposure. For each problem give the file and line, how it is exploited, how serious it is and the fix. Leave out theory. Change nothing." },
    Prompt { name: "simplify", help: "Clean up changed code without changing what it does", title: "Simplify code", read_only: false, needs_text: false, text: "Simplify code without changing what it does. Work on this if it names something: “{text}”. Otherwise work on the commits on this branch that are not on the default branch, or the last commit if there are none.\nReuse helpers that already exist, remove repetition and dead code, and undo needless layers. Run the tests before and after and report both results." },
    Prompt { name: "init", help: "Write an AGENTS.md that tells agents about this project", title: "Write AGENTS.md", read_only: false, needs_text: false, text: "Write AGENTS.md at the root of this project, or improve the one that is there. Keep it under 80 lines. Include only what an agent cannot see quickly: how to build, test and lint, including one single test; how the main parts fit together; and rules that are easy to break. Run each command before you write it down. If the project has a CLAUDE.md, keep it and do not repeat it. If it has none, add one that contains only @AGENTS.md. {text}" },
    Prompt { name: "verify", help: "Run the app and prove a change works", title: "Verify a change", read_only: false, needs_text: false, text: "Prove that this works by building and running the project and watching the result, not only with tests: {text}\nIf nothing is named, check the last commit. Report what you ran, what you saw, and anything that did not work. Do not fix it yet." },
    Prompt { name: "run", help: "Start the project and report what happens", title: "Run the project", read_only: false, needs_text: false, text: "Build and start this project the way its documentation says. {text}\nUse it enough to see whether it works. Report the exact commands, what you saw and any errors. Stop everything you started." },
    Prompt { name: "debug", help: "Find the cause of a problem: /debug <what is wrong>", title: "Debug", read_only: false, needs_text: true, text: "Find the cause of this problem: {text}\nReproduce it first. Narrow it down with evidence, not guesses. Then fix the cause, add a test that failed before the fix, and report the cause in one or two sentences." },
    Prompt { name: "deep-research", help: "Research a question and cite sources: /deep-research <question>", title: "Research", read_only: false, needs_text: true, text: "Research this question: {text}\nSearch widely, read the original sources, and check important claims in a second, independent source. Answer first, then give the evidence with a link for every claim. Say what is uncertain and what you could not find." },
    Prompt { name: "pr-comments", help: "Collect the open comments on a pull request", title: "Pull request comments", read_only: true, needs_text: false, text: "Use gh to read the review comments on this pull request: “{text}”. If none is named, use the one for the current branch.\n{checkout}\nList the unresolved comments by file, with the link, what is asked and whether you agree. Reply to nothing and change nothing." },
];

pub fn prompt(name: &str) -> Option<&'static Prompt> { PROMPTS.iter().find(|p| p.name == name) }

impl Prompt {
    pub fn filled(&self, text: &str, root: Option<&str>) -> String {
        let checkout = root.map(|r| format!("The person's own checkout is at {r}. It may have uncommitted changes that your copy does not have. Read them there with git -C, and change nothing there.")).unwrap_or_default();
        self.text.replace("{checkout}", &checkout).replace("\n\n", "\n").replace("{text}", text).trim().into()
    }
}

/// How the agent's own command line is opened on a command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Launch {
    /// Claude Code runs a slash command given as its first prompt.
    Slash,
    /// The same, inside the open task's session.
    Session,
    /// Runs and ends, so its output stays until the person presses enter.
    Arguments(&'static [&'static str]),
    /// Codex sends a starting prompt to the model, so the person types the command there.
    Typed,
}
use Launch::*;

/// Commands about the agent itself: its sign-in, plugins, connections and cloud features. They open in the agent's own
/// command line, inside this terminal, so they always match the version that is installed.
pub struct Guest { pub name: &'static str, pub help: &'static str, claude: Option<Launch>, codex: Option<Launch> }

const fn g(name: &'static str, help: &'static str, claude: Option<Launch>, codex: Option<Launch>) -> Guest { Guest { name, help, claude, codex } }

pub const GUESTS: &[Guest] = &[
    g("mcp", "Connected tools (MCP servers)", Some(Slash), Some(Arguments(&["mcp", "list"]))),
    g("plugin", "Install and manage plugins", Some(Slash), Some(Typed)),
    g("hooks", "Hooks that run around agent actions", Some(Slash), Some(Typed)),
    g("login", "Sign the agent in", Some(Arguments(&["auth", "login"])), Some(Arguments(&["login"]))),
    g("logout", "Sign the agent out", Some(Arguments(&["auth", "logout"])), Some(Arguments(&["logout"]))),
    g("update", "Update the agent", Some(Arguments(&["update"])), Some(Arguments(&["update"]))),
    g("import", "Bring in settings from another agent", Some(Slash), Some(Typed)),
    g("ide", "Connect an editor", Some(Slash), Some(Typed)),
    g("fast", "Faster output, if your plan has it", Some(Slash), Some(Typed)),
    g("voice", "Talk instead of typing", Some(Slash), Some(Typed)),
    g("feedback", "Send feedback to the agent's maker", Some(Slash), Some(Typed)),
    g("context", "What fills this task's context", Some(Session), None),
    g("remote-control", "Continue this session from claude.ai", Some(Session), None),
    g("steward", "Watch a pull request until it merges", Some(Slash), None),
    g("autofix-pr", "Fix a pull request in the cloud when checks fail", Some(Slash), None),
    g("ultrareview", "A deep review in the cloud", Some(Slash), None),
    g("teleport", "Bring a cloud session into Claude Code", Some(Slash), None),
    g("apps", "Connected apps", None, Some(Typed)),
    g("experimental", "Codex features you can turn on", None, Some(Arguments(&["features", "list"]))),
    g("debug-config", "Where each Codex setting comes from", None, Some(Typed)),
    g("daybreak", "Codex cyber access, if your account has it", None, Some(Typed)),
    g("access", "Verification programs of your account", Some(Slash), None),
    g("advisor", "A second model that advises Claude", Some(Slash), None),
    g("artifact-capabilities", "What published pages can do", Some(Slash), None),
    g("artifact-diagramming", "Guidance for diagrams in pages", Some(Slash), None),
    g("artifacts", "Pages Claude published for you", Some(Slash), None),
    g("auto-mode-setup", "Set up auto mode", Some(Slash), None),
    g("autocompact", "When Claude Code compacts by itself", Some(Slash), None),
    g("chrome", "Claude in Chrome settings", Some(Slash), None),
    g("claude-api", "Help with the Claude API", Some(Slash), None),
    g("claude-approvals", "Rules for approving pull requests", Some(Slash), None),
    g("claude-in-chrome", "Do something in your browser", Some(Slash), None),
    g("dataviz", "Design charts", Some(Slash), None),
    g("design", "Draft screens and posters", Some(Slash), None),
    g("design-login", "Sign in to Claude Design", Some(Slash), None),
    g("design-sync", "Publish your design system", Some(Slash), None),
    g("eval-builder", "Test code review on your past bugs", Some(Slash), None),
    g("fewer-permission-prompts", "Allow common safe commands", Some(Slash), None),
    g("heapdump", "Memory report for Claude Code", Some(Slash), None),
    g("insights", "A report on how you use Claude Code", Some(Slash), None),
    g("install-github-app", "Claude in GitHub", Some(Slash), None),
    g("install-slack-app", "Claude in Slack", Some(Slash), None),
    g("mobile", "The Claude phone app", Some(Slash), None),
    g("motion", "Make an animation", Some(Slash), None),
    g("output-style", "How Claude Code writes", Some(Slash), None),
    g("passes", "Share a free week", Some(Slash), None),
    g("plugin-authoring", "Write a Claude Code plugin", Some(Slash), None),
    g("powerup", "Short lessons about Claude Code", Some(Slash), None),
    g("privacy-settings", "Privacy settings of your account", Some(Slash), None),
    g("radio", "Lo-fi radio", Some(Slash), None),
    g("rate-limit-options", "What to do at a usage limit", Some(Slash), None),
    g("remote-env", "Cloud environment for new sessions", Some(Slash), None),
    g("run-skill-generator", "Teach Claude how to run this project", Some(Slash), None),
    g("sandbox", "Claude Code's own sandbox", Some(Slash), None),
    g("setup-bedrock", "Use Amazon Bedrock", Some(Slash), None),
    g("setup-vertex", "Use Google Cloud", Some(Slash), None),
    g("skill-doctor", "What each skill costs", Some(Slash), None),
    g("slides", "Make a presentation", Some(Slash), None),
    g("stickers", "Claude Code stickers", Some(Slash), None),
    g("team-onboarding", "A guide for your team", Some(Slash), None),
    g("terminal-setup", "Keys for your terminal", Some(Slash), None),
    g("update-config", "Change Claude Code settings in words", Some(Slash), None),
    g("upgrade", "Change your plan", Some(Slash), None),
    g("usage-credits", "Credits for after the limit", Some(Slash), None),
    g("web-setup", "Connect GitHub for cloud sessions", Some(Slash), None),
    g("whiteboard", "Make a whiteboard", Some(Slash), None),
    g("workflow-authoring", "Write Claude Code workflows", Some(Slash), None),
];

pub const GUEST_ALIASES: &[(&str, &str)] = &[("plugins", "plugin"), ("bug", "feedback"), ("ios", "mobile"), ("android", "mobile"), ("rc", "remote-control"), ("ship:steward", "steward"), ("tp", "teleport")];

pub fn guest(name: &str) -> Option<&'static Guest> {
    let name = GUEST_ALIASES.iter().find(|a| a.0 == name).map_or(name, |a| a.1);
    GUESTS.iter().find(|g| g.name == name)
}

impl Guest {
    pub fn launch(&self, agent: Agent) -> Option<Launch> { match agent { Agent::ClaudeCode => self.claude, Agent::Codex => self.codex, Agent::Acp => None } }
    pub fn agents(&self) -> Vec<Agent> { Agent::ALL.into_iter().filter(|a| self.launch(*a).is_some()).collect() }
}

/// Another program that gets this terminal until it ends.
#[derive(Clone, Debug, PartialEq)]
pub struct Visit {
    pub arguments: Vec<String>, pub directory: String,
    /// More programs, each run only after the one before it worked.
    pub then: Vec<Vec<String>>,
    /// Printed first, so it is clear which program is on screen and how to come back.
    pub note: String,
    /// Keeps its output on screen until the person presses enter.
    pub waits: bool,
}
