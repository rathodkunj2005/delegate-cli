//! The requests and replies of the Mac app's control protocol, version 2, in the JSON shape Swift gives them.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const VERSION: u32 = 2;
pub const MAXIMUM_MESSAGE: usize = 6_291_456;
pub const MAXIMUM_REVIEW: usize = 2_097_152;
pub const MAXIMUM_PROMPT: usize = 262_144;
pub const MAXIMUM_MEMORY: usize = 4_096;

/// Swift writes UUIDs in capitals.
pub mod id {
    use serde::{Deserialize, Deserializer, Serializer};
    use uuid::Uuid;
    pub fn text(id: &Uuid) -> String { id.hyphenated().to_string().to_uppercase() }
    pub fn serialize<S: Serializer>(id: &Uuid, s: S) -> Result<S::Ok, S::Error> { s.serialize_str(&text(id)) }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Uuid, D::Error> { Uuid::deserialize(d) }
    pub mod option {
        use super::*;
        pub fn serialize<S: Serializer>(id: &Option<Uuid>, s: S) -> Result<S::Ok, S::Error> {
            match id { Some(id) => s.serialize_str(&text(id)), None => s.serialize_none() }
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Uuid>, D::Error> { Option::<Uuid>::deserialize(d) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Agent { ClaudeCode, Codex, Acp }

impl Agent {
    pub const ALL: [Agent; 3] = [Agent::ClaudeCode, Agent::Codex, Agent::Acp];
    pub fn name(self) -> &'static str { match self { Agent::ClaudeCode => "Claude Code", Agent::Codex => "Codex", Agent::Acp => "ACP agent" } }
    pub fn key(self) -> &'static str { match self { Agent::ClaudeCode => "claude", Agent::Codex => "codex", Agent::Acp => "acp" } }
    pub fn parse(text: &str) -> Option<Agent> {
        match text.to_lowercase().as_str() {
            "claude" | "claudecode" => Some(Agent::ClaudeCode),
            "codex" => Some(Agent::Codex),
            "acp" | "delegate-acp-agent" => Some(Agent::Acp),
            _ => None,
        }
    }
    pub fn efforts(self) -> &'static [&'static str] {
        match self {
            Agent::ClaudeCode => &["low", "medium", "high", "xhigh", "max"],
            Agent::Codex => &["low", "medium", "high", "xhigh", "max", "ultra"],
            Agent::Acp => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Access { ReadOnly, Scoped, SystemWide }

impl Access {
    pub fn title(self) -> &'static str {
        match self {
            Access::ReadOnly => "Read only",
            Access::Scoped => "Can edit the task workspace",
            Access::SystemWide => "Full access to this computer",
        }
    }
    pub fn key(self) -> &'static str { match self { Access::ReadOnly => "readOnly", Access::Scoped => "scoped", Access::SystemWide => "systemWide" } }
    pub fn parse(text: &str) -> Option<Access> { [Access::ReadOnly, Access::Scoped, Access::SystemWide].into_iter().find(|a| a.key().eq_ignore_ascii_case(text)) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State { Todo, InProgress, NeedsInput, Review, Done, Abandoned, Archived }

impl State {
    pub fn title(self) -> &'static str {
        match self {
            State::Todo => "Ready", State::InProgress => "Running", State::NeedsInput => "Needs you", State::Review => "Review",
            State::Done => "Done", State::Abandoned => "Abandoned", State::Archived => "Archived",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Execution { Idle, Queued, Running, AwaitingInput, Blocked, AwaitingReview, Failed, Interrupted }

impl Execution {
    pub fn badge(self) -> Option<&'static str> {
        match self {
            Execution::Idle | Execution::AwaitingInput | Execution::AwaitingReview => None,
            Execution::Queued => Some("Queued"), Execution::Running => Some("Running"), Execution::Blocked => Some("Blocked"),
            Execution::Failed => Some("Failed"), Execution::Interrupted => Some("Interrupted"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own_computer: Option<bool>,
    /// Also the key that makes sending the same request twice return the same task.
    #[serde(with = "id")]
    pub id: Uuid,
    pub prompt: String,
    pub agent: Agent,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    #[serde(rename = "projectID", default, with = "id::option", skip_serializing_if = "Option::is_none")]
    pub project_id: Option<Uuid>,
    pub plan_first: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Answer {
    #[serde(rename = "questionID")]
    pub question_id: String,
    #[serde(rename = "optionIDs")]
    pub option_ids: Vec<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Request {
    Board {},
    Task { #[serde(with = "id")] id: Uuid },
    Create { #[serde(rename = "_0")] new: NewTask },
    Send { #[serde(with = "id")] id: Uuid, text: String },
    Answer { #[serde(with = "id")] id: Uuid, token: String, answers: Vec<Answer> },
    Stop { #[serde(with = "id")] id: Uuid },
    Retry { #[serde(with = "id")] id: Uuid },
    Archive { #[serde(with = "id")] id: Uuid },
    SetModel { #[serde(with = "id")] id: Uuid, model: String },
    SetEffort { #[serde(with = "id")] id: Uuid, effort: String },
    SetAccess { #[serde(with = "id")] id: Uuid, access: Access },
    Rename { #[serde(with = "id")] id: Uuid, title: String },
    Delete { #[serde(with = "id")] id: Uuid },
    Review { #[serde(with = "id")] id: Uuid },
    Accept { #[serde(with = "id")] id: Uuid, token: String },
    Approval { #[serde(with = "id")] id: Uuid, allow: bool },
    Open { #[serde(default, with = "id::option", skip_serializing_if = "Option::is_none")] id: Option<Uuid> },
    Share { id: String, enabled: bool },
    SwitchAgent { #[serde(with = "id")] id: Uuid, agent: Agent, note: String },
    Fresh { #[serde(with = "id")] id: Uuid, note: String },
    Undo { #[serde(with = "id")] id: Uuid },
    Check { #[serde(with = "id")] id: Uuid, #[serde(rename = "newID", with = "id")] new_id: Uuid, agent: Agent },
    Attach { #[serde(with = "id")] id: Uuid, paths: Vec<String> },
    Remember { text: String, #[serde(skip_serializing_if = "Option::is_none")] directory: Option<String>, #[serde(rename = "projectID", default, with = "id::option", skip_serializing_if = "Option::is_none")] project_id: Option<Uuid> },
    /// A project's folder and instructions, which the board leaves out.
    Project { #[serde(with = "id")] id: Uuid },
    /// Makes the project when its ID is new. What is None stays as it is.
    SaveProject { #[serde(with = "id")] id: Uuid, #[serde(skip_serializing_if = "Option::is_none")] name: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] path: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] instructions: Option<String> },
    RemoveProject { #[serde(with = "id")] id: Uuid },
    /// What the task's files look like now, also while an agent works. Accepting needs `Review`.
    Changes { #[serde(with = "id")] id: Uuid },
    /// Commits what was accepted, when accepting did not.
    Commit { #[serde(with = "id")] id: Uuid, message: String },
    /// No project puts the task on its own.
    MoveTask { #[serde(with = "id")] id: Uuid, #[serde(rename = "projectID", default, with = "id::option", skip_serializing_if = "Option::is_none")] project_id: Option<Uuid> },
    Usage {},
    ReleaseNotes {},
    /// Only this tool has these two: there is no app window with a Settings page.
    Settings { #[serde(skip_serializing_if = "Option::is_none")] key: Option<String>, #[serde(skip_serializing_if = "Option::is_none")] value: Option<String> },
    Shutdown {},
}

impl Request {
    pub fn changes_work(&self) -> bool {
        !matches!(self, Request::Board {} | Request::Task { .. } | Request::Usage {} | Request::ReleaseNotes {} | Request::Project { .. } | Request::Changes { .. } | Request::Settings { key: None, .. })
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Envelope { pub version: u32, pub request: Request }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentInfo {
    pub kind: Agent, pub usable: bool, pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    #[serde(with = "id")]
    pub id: Uuid,
    pub name: String,
    /// Empty for a project without a folder.
    pub path: String,
}
impl Project {
    pub fn folder(&self) -> Option<&str> { Some(self.path.as_str()).filter(|p| !p.is_empty()) }
}
pub const MAXIMUM_INSTRUCTIONS: usize = 4_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group { NeedsYou, Working, Review, Todo, Done }
impl Group { pub const ALL: [Group; 5] = [Group::NeedsYou, Group::Working, Group::Review, Group::Todo, Group::Done]; }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    #[serde(with = "id")]
    pub id: Uuid,
    pub title: String,
    pub state: State,
    pub execution: Execution,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<Agent>,
    #[serde(rename = "projectID", default, with = "id::option", skip_serializing_if = "Option::is_none")]
    pub project_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Seconds since 2001 on the wire, ISO 8601 in `--json` output.
    pub updated_at: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
}

pub fn short_id(id: &Uuid) -> String { id.simple().to_string()[..8].to_string() }

impl Task {
    pub fn short(&self) -> String { short_id(&self.id) }
    pub fn group(&self) -> Group {
        if self.waiting.is_some() || matches!(self.execution, Execution::Failed | Execution::Interrupted | Execution::Blocked) || self.state == State::NeedsInput { return Group::NeedsYou; }
        match self.state {
            State::Todo => Group::Todo,
            State::InProgress if self.execution == Execution::AwaitingInput => Group::NeedsYou,
            State::InProgress => Group::Working,
            State::NeedsInput => Group::NeedsYou,
            State::Review => Group::Review,
            State::Done | State::Abandoned | State::Archived => Group::Done,
        }
    }
    pub fn is_working(&self) -> bool { matches!(self.execution, Execution::Running | Execution::Queued) }
    pub fn status(&self) -> &'static str {
        if self.waiting.is_some() { return "Decision needed"; }
        if let Some(badge) = self.execution.badge() { return badge; }
        if self.state == State::InProgress && self.execution == Execution::AwaitingInput { State::NeedsInput.title() } else { self.state.title() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    #[serde(with = "id")]
    pub id: Uuid,
    #[serde(rename = "taskID", with = "id")]
    pub task_id: Uuid,
    pub task_title: String, pub agent: Agent, pub access: String, pub writes: String, pub gaps: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sharing { pub id: String, pub project: String }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Board {
    pub app_version: String, pub tasks: Vec<Task>, pub projects: Vec<Project>, pub agents: Vec<AgentInfo>,
    pub access: String, pub slots: usize, pub running: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approval: Option<Approval>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sharing: Option<Sharing>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QuestionOption { pub id: String, pub label: String, #[serde(default)] pub detail: String }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String, pub prompt: String, pub options: Vec<QuestionOption>, pub allows_multiple: bool, pub allows_custom_answer: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub task: Task,
    pub request: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub questions: Vec<Question>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question_token: Option<String>,
    pub changed_files: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub access: String,
    pub queued_messages: usize,
    pub plan_ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_token: Option<String>,
    pub accept_effects: Vec<String>,
    pub feed_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub access_mode: Option<Access>,
    #[serde(rename = "sessionID", skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_arguments: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub token: String, pub text: String, pub is_diff: bool, pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accept_effects: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reply {
    Board { #[serde(rename = "_0")] board: Board },
    Task { #[serde(rename = "_0")] detail: Box<Detail> },
    Review { #[serde(rename = "_0")] review: Review },
    Text { title: String, lines: Vec<String> },
    Done { message: String },
    Failed { message: String },
}

impl Reply {
    pub fn done(message: impl Into<String>) -> Reply { Reply::Done { message: message.into() } }
    pub fn failed(message: impl Into<String>) -> Reply { Reply::Failed { message: message.into() } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_have_the_shape_swift_writes() {
        let id = Uuid::parse_str("0b9ad1f2-0000-4000-8000-000000000001").unwrap();
        let text = |r: &Request| serde_json::to_string(r).unwrap();
        assert_eq!(text(&Request::Board {}), r#"{"board":{}}"#);
        assert_eq!(text(&Request::Task { id }), r#"{"task":{"id":"0B9AD1F2-0000-4000-8000-000000000001"}}"#);
        assert_eq!(text(&Request::Open { id: None }), r#"{"open":{}}"#);
        assert_eq!(text(&Request::Check { id, new_id: id, agent: Agent::ClaudeCode }),
            r#"{"check":{"id":"0B9AD1F2-0000-4000-8000-000000000001","newID":"0B9AD1F2-0000-4000-8000-000000000001","agent":"claudeCode"}}"#);
        let created: Request = serde_json::from_str(r#"{"create":{"_0":{"id":"0B9AD1F2-0000-4000-8000-000000000001","prompt":"x","agent":"codex","planFirst":false}}}"#).unwrap();
        assert!(matches!(created, Request::Create { new } if new.agent == Agent::Codex && new.directory.is_none()));
    }

    #[test]
    fn a_decision_outranks_the_running_state() {
        let mut task = Task { id: Uuid::new_v4(), title: "t".into(), state: State::InProgress, execution: Execution::Queued, agent: None, project_id: None, project: None, updated_at: 0.0, activity: None, waiting: None };
        assert_eq!(task.group(), Group::Working);
        task.waiting = Some("Allow?".into());
        assert_eq!((task.group(), task.status()), (Group::NeedsYou, "Decision needed"));
    }
}
