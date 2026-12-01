//! Simple, T3-Code-style coding subagents over a built-in MCP server
//! (`monocode-gpui delegate-mcp`).
//!
//! Ordinary coding chats get four focused MCP tools instead of a shell CLI and
//! a multi-step orchestration state machine:
//! - `orchestrator_capabilities`: discover installed harnesses, models,
//!   options (effort/thinking/fast/tier) and runtime modes once per thread.
//! - `delegate_task`: start one child coding agent with only `task` (no parent
//!   history), optional cross-provider/model/options target, optional
//!   `isolation: "worktree"` (defaults to `"shared"`), and `mode: "async"`
//!   (default, wakes parent automatically) or `"wait"` (up to 45 s).
//! - `task_status`: read a delegated child's state and summary (marks delivered).
//! - `task_cancel`: cancel a running child (and its descendants) and clean up
//!   an unchanged temporary worktree.
//!
//! Child sessions inherit the parent's `AccessMode` capped by `at_most`, surface
//! any approval/question directly to the user rather than proxying through the
//! parent model, and never receive delegation tools themselves unless asked.
use super::isolation::Worker;
use crate::{accounts::Profile, provider::Kind};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// MCP server name exposed to Claude, Codex and ACP providers.
pub const MCP_SERVER: &str = "monocode_delegate";
/// Claude Code `--allowedTools` entry so delegation calls never prompt the user.
pub const CLAUDE_ALLOWED_TOOLS: &str = "mcp__monocode_delegate";
/// Environment variable carrying the app executable path when delegation is on.
pub const EXECUTABLE_VAR: &str = "MONOCODE_DELEGATE_EXECUTABLE";
/// Maximum synchronous wait duration for `mode: "wait"` (in milliseconds).
pub const MAX_WAIT_MS: u64 = 45_000;
/// Maximum concurrent active delegated subagents per parent chat.
pub const MAX_CONCURRENT: usize = 6;
const MAX_TASK_CHARS: usize = 240_000;
const MAX_TITLE_CHARS: usize = 160;
const MAX_SUMMARY_CHARS: usize = 16_000;

const ENV_KEYS: [&str; 4] = [
    crate::mono::bridge::ENDPOINT_VAR,
    "MONOCODE_APP_TOKEN",
    "MONOCODE_APP_SESSION",
    EXECUTABLE_VAR,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Implementation,
    Research,
    Review,
    Design,
    Test,
    #[default]
    General,
}

impl Role {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "implementation" => Some(Self::Implementation),
            "research" => Some(Self::Research),
            "review" => Some(Self::Review),
            "design" => Some(Self::Design),
            "test" => Some(Self::Test),
            "general" => Some(Self::General),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Implementation => "implementation",
            Self::Research => "research",
            Self::Review => "review",
            Self::Design => "design",
            Self::Test => "test",
            Self::General => "general",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Implementation => "Implementation",
            Self::Research => "Research",
            Self::Review => "Review",
            Self::Design => "Design",
            Self::Test => "Test",
            Self::General => "General",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Isolation {
    #[default]
    Shared,
    Worktree,
}

impl Isolation {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "shared" => Some(Self::Shared),
            "worktree" => Some(Self::Worktree),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Worktree => "worktree",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Async,
    Wait,
}

impl Mode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "async" => Some(Self::Async),
            "wait" => Some(Self::Wait),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    #[default]
    Working,
    WaitingForChildren,
    ResultAvailable,
    Failed,
    Cancelled,
}

impl WorkState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::WaitingForChildren => "waiting_for_children",
            Self::ResultAvailable => "result_available",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn terminal(self) -> bool {
        matches!(self, Self::ResultAvailable | Self::Failed | Self::Cancelled)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Target {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub options: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartRequest {
    pub task: String,
    pub title: String,
    pub role: Role,
    pub isolation: Isolation,
    pub mode: Mode,
    pub timeout_ms: u64,
    pub runtime_mode: Option<String>,
    pub target: Target,
    pub client_request_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Delegation {
    pub id: String,
    pub parent_session: i64,
    pub child_session: Option<i64>,
    pub title: String,
    pub task: String,
    pub role: Role,
    pub isolation: Isolation,
    pub provider: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub state: WorkState,
    pub summary: Option<String>,
    pub error: Option<String>,
    pub delivered: bool,
    pub needs_input: bool,
    pub started_at: u64,
    pub finished_at: Option<u64>,
    pub worktree: Option<Worker>,
    pub changed_files: Vec<String>,
    pub worktree_applied: bool,
}

impl Default for Delegation {
    fn default() -> Self {
        Self {
            id: String::new(),
            parent_session: 0,
            child_session: None,
            title: String::new(),
            task: String::new(),
            role: Role::General,
            isolation: Isolation::Shared,
            provider: String::new(),
            model: None,
            effort: None,
            state: WorkState::Working,
            summary: None,
            error: None,
            delivered: false,
            needs_input: false,
            started_at: 0,
            finished_at: None,
            worktree: None,
            changed_files: Vec::new(),
            worktree_applied: false,
        }
    }
}

impl Delegation {
    pub fn status_json(&self) -> Value {
        let mut out = json!({
            "taskId": self.id,
            "childSessionId": self.child_session,
            "title": self.title,
            "role": self.role.as_str(),
            "isolation": self.isolation.as_str(),
            "provider": self.provider,
            "model": self.model,
            "workState": self.state.as_str(),
            "needsInput": self.needs_input,
        });
        if let Some(effort) = &self.effort {
            out["effort"] = json!(effort);
        }
        if let Some(summary) = &self.summary {
            out["summary"] = json!(summary);
        }
        if let Some(error) = &self.error {
            out["error"] = json!(error);
        }
        if let Some(worktree) = &self.worktree {
            out["worktreePath"] = json!(worktree.checkout);
            if !worktree.branch.is_empty() {
                out["branch"] = json!(worktree.branch);
            }
            if !self.changed_files.is_empty() {
                out["changedFiles"] = json!(self.changed_files);
            }
            if self.worktree_applied {
                out["worktreeApplied"] = json!(true);
            }
        }
        out
    }

    pub fn to_child_item(&self) -> ChildAgentItem {
        let status = if self.needs_input && !self.state.terminal() {
            ChildStatus::NeedsInput
        } else {
            match self.state {
                WorkState::Working | WorkState::WaitingForChildren => ChildStatus::Working,
                WorkState::ResultAvailable => ChildStatus::Done,
                WorkState::Failed => ChildStatus::Failed,
                WorkState::Cancelled => ChildStatus::Cancelled,
            }
        };
        let detail = if self.needs_input && !self.state.terminal() {
            "Needs approval or input".to_owned()
        } else if let Some(err) = &self.error {
            first_line(err)
        } else if let Some(summary) = &self.summary {
            first_line(strip_status_prefix(summary))
        } else {
            String::new()
        };
        ChildAgentItem {
            id: self.id.clone(),
            source: ChildSource::Delegated {
                task_id: self.id.clone(),
                session_id: self.child_session,
                worktree_branch: self
                    .worktree
                    .as_ref()
                    .map(|w| w.branch.clone())
                    .filter(|b| !b.is_empty()),
                changed_files: self.changed_files.clone(),
                worktree_applied: self.worktree_applied,
            },
            title: self.title.clone(),
            role: Some(self.role.label().to_owned()),
            provider: self.provider.clone(),
            model: self.model.clone(),
            status,
            detail,
            started_at: self.started_at,
            finished_at: self.finished_at,
        }
    }
}

/// Unified subagent status shared by native provider subagents and delegated
/// child sessions in the conversation's Subagent Bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildStatus {
    Working,
    NeedsInput,
    Done,
    Failed,
    Cancelled,
}

impl ChildStatus {
    pub fn active(self) -> bool {
        matches!(self, Self::Working | Self::NeedsInput)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Working => "Working",
            Self::NeedsInput => "Needs you",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Cancelled => "Cancelled",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChildSource {
    /// A harness-native subagent rendered inline in the transcript (Claude
    /// `Agent`/`Task`, Codex `collabAgentToolCall`, etc.).
    Native { tool_id: String },
    /// A cross-provider or isolated child session launched via `delegate_task`.
    Delegated {
        task_id: String,
        session_id: Option<i64>,
        worktree_branch: Option<String>,
        changed_files: Vec<String>,
        worktree_applied: bool,
    },
}

/// One pill in the conversation's unified Subagent Bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChildAgentItem {
    pub id: String,
    pub source: ChildSource,
    pub title: String,
    pub role: Option<String>,
    pub provider: String,
    pub model: Option<String>,
    pub status: ChildStatus,
    pub detail: String,
    pub started_at: u64,
    pub finished_at: Option<u64>,
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
        .chars()
        .take(160)
        .collect()
}

/// Strip the leading `"Ready\n"` status line produced by `external_outcome()`
/// so summaries and UI pills show the child's actual findings.
pub fn strip_status_prefix(text: &str) -> &str {
    let trimmed = text.trim();
    if let Some(rest) = trimmed.strip_prefix("Ready") {
        let rest = rest.trim_start_matches(['\r', '\n']);
        if !rest.is_empty() {
            return rest.trim();
        }
    }
    trimmed
}

pub fn cap_summary(text: &str) -> String {
    let trimmed = strip_status_prefix(text);
    if trimmed.chars().count() <= MAX_SUMMARY_CHARS {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(MAX_SUMMARY_CHARS).collect();
    out.push_str("\n… (truncated)");
    out
}

fn derive_title(task: &str, role: Role) -> String {
    let line = first_line(task);
    if line.is_empty() {
        return format!("{} subagent", role.label());
    }
    let short: String = line.chars().take(72).collect();
    if line.chars().count() > 72 {
        format!("{short}…")
    } else {
        short
    }
}

fn reject_unknown(
    object: &serde_json::Map<String, Value>,
    allowed: &[&str],
    name: &str,
) -> Result<(), String> {
    let unknown: Vec<&str> = object
        .keys()
        .map(String::as_str)
        .filter(|key| !allowed.contains(key))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Unknown {name} field{}: {}. Allowed: {}.",
        if unknown.len() > 1 { "s" } else { "" },
        unknown.join(", "),
        allowed.join(", ")
    ))
}

/// Validate and normalize a `delegate_task` input object.
pub fn parse_start_request(input: &Value) -> Result<StartRequest, String> {
    let object = input
        .as_object()
        .ok_or("delegate_task input must be a JSON object")?;
    reject_unknown(
        object,
        &[
            "task",
            "title",
            "role",
            "isolation",
            "mode",
            "timeoutMs",
            "runtimeMode",
            "target",
            "clientRequestId",
        ],
        "delegate_task",
    )?;
    let task = object
        .get("task")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("task is required and must be a non-empty string")?;
    if task.chars().count() > MAX_TASK_CHARS {
        return Err(format!("task must be at most {MAX_TASK_CHARS} characters"));
    }
    let role = match object.get("role") {
        None | Some(Value::Null) => Role::General,
        Some(Value::String(s)) => Role::parse(s).ok_or_else(|| {
            format!("Invalid role \"{s}\". Use: implementation, research, review, design, test, general.")
        })?,
        _ => return Err("role must be a string".into()),
    };
    let title = match object.get("title") {
        None | Some(Value::Null) => derive_title(task, role),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                derive_title(task, role)
            } else if trimmed.chars().count() > MAX_TITLE_CHARS {
                return Err(format!(
                    "title must be at most {MAX_TITLE_CHARS} characters"
                ));
            } else {
                trimmed.to_owned()
            }
        }
        _ => return Err("title must be a string".into()),
    };
    let isolation = match object.get("isolation") {
        None | Some(Value::Null) => Isolation::Shared,
        Some(Value::String(s)) => Isolation::parse(s)
            .ok_or_else(|| format!("Invalid isolation \"{s}\". Use \"shared\" or \"worktree\"."))?,
        _ => return Err("isolation must be a string".into()),
    };
    let mode = match object.get("mode") {
        None | Some(Value::Null) => Mode::Async,
        Some(Value::String(s)) => Mode::parse(s)
            .ok_or_else(|| format!("Invalid mode \"{s}\". Use \"async\" or \"wait\"."))?,
        _ => return Err("mode must be a string".into()),
    };
    let timeout_ms = match object.get("timeoutMs") {
        None | Some(Value::Null) => MAX_WAIT_MS,
        Some(value) => {
            let ms = value
                .as_u64()
                .ok_or("timeoutMs must be a positive integer")?;
            ms.clamp(1_000, MAX_WAIT_MS)
        }
    };
    let runtime_mode = match object.get("runtimeMode") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed == "inherit" {
                None
            } else if matches!(
                trimmed,
                "read-only" | "supervised" | "auto-accept-edits" | "auto" | "full-access"
            ) {
                Some(trimmed.to_owned())
            } else {
                return Err(format!(
                    "Invalid runtimeMode \"{trimmed}\". Use inherit, read-only, supervised, auto-accept-edits, auto, or full-access."
                ));
            }
        }
        _ => return Err("runtimeMode must be a string".into()),
    };
    let target = parse_target(object.get("target"))?;
    let client_request_id = match object.get("clientRequestId") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.len() > 128
                || !trimmed
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            {
                return Err(
                    "clientRequestId must be 1-128 ASCII letters, digits, '-' or '_'".into(),
                );
            } else {
                Some(trimmed.to_owned())
            }
        }
        _ => return Err("clientRequestId must be a string".into()),
    };
    Ok(StartRequest {
        task: task.to_owned(),
        title,
        role,
        isolation,
        mode,
        timeout_ms,
        runtime_mode,
        target,
        client_request_id,
    })
}

fn parse_target(value: Option<&Value>) -> Result<Target, String> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(Target::default());
    };
    let object = value.as_object().ok_or("target must be a JSON object")?;
    reject_unknown(
        object,
        &["provider", "harness", "model", "effort", "options"],
        "target",
    )?;
    let provider = object
        .get("provider")
        .or_else(|| object.get("harness"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let model = object
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let mut options = HashMap::new();
    if let Some(raw) = object.get("options").filter(|v| !v.is_null()) {
        let map = raw
            .as_object()
            .ok_or("target.options must be a JSON object")?;
        for (k, v) in map {
            let val = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.to_string(),
                _ => {
                    return Err(format!(
                        "target.options.{k} must be a string, boolean or number"
                    ))
                }
            };
            options.insert(k.clone(), val);
        }
    }
    if let Some(effort) = object
        .get("effort")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        options
            .entry("effort".into())
            .or_insert_with(|| effort.to_owned());
    }
    Ok(Target {
        provider,
        model,
        options,
    })
}

pub fn parse_task_id(input: &Value, action: &str) -> Result<String, String> {
    let object = input
        .as_object()
        .ok_or_else(|| format!("{action} input must be a JSON object"))?;
    let allowed: &[&str] = if action == "task_cancel" {
        &["taskId", "reason", "clientRequestId"]
    } else {
        &["taskId"]
    };
    reject_unknown(object, allowed, action)?;
    object
        .get("taskId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 128)
        .map(str::to_owned)
        .ok_or_else(|| format!("{action} requires a non-empty taskId"))
}

/// Parse `task_status` input: `taskId` is optional; omitting it lists all
/// delegated tasks belonging to this thread.
pub fn parse_optional_task_id(input: &Value) -> Result<Option<String>, String> {
    let object = input
        .as_object()
        .ok_or_else(|| "task_status input must be a JSON object".to_owned())?;
    reject_unknown(object, &["taskId"], "task_status")?;
    match object.get("taskId") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else if trimmed.len() <= 128 {
                Ok(Some(trimmed.to_owned()))
            } else {
                Err("taskId must be at most 128 characters".into())
            }
        }
        _ => Err("taskId must be a string".into()),
    }
}

/// Fast, low-token capabilities discovery for `orchestrator_capabilities`.
/// Uses cached model catalogs first (0ms latency) and only probes installed
/// harnesses with an empty cache; drops unavailable harnesses and verbose labels.
pub fn capabilities_catalog(
    profiles: Vec<(Kind, Profile)>,
    search: Option<&str>,
) -> Result<Value, String> {
    let jobs: Vec<_> = profiles
        .into_iter()
        .filter(|(kind, _)| crate::provider::resolve(*kind).is_some())
        .map(|(kind, profile)| {
            std::thread::spawn(move || {
                let cached = crate::catalog::cached_models_for(kind, &profile).unwrap_or_default();
                let models = if !cached.is_empty() {
                    cached
                } else {
                    crate::catalog::models_for(kind, &profile).unwrap_or_default()
                };
                let compact_models: Vec<Value> = models
                    .iter()
                    .map(|m| {
                        let controls = crate::app_access::model_controls(kind, m);
                        let mut entry = json!({"id": m.id});
                        if !m.name.is_empty() && m.name != m.id {
                            entry["name"] = json!(m.name);
                        }
                        if !controls.is_empty() {
                            let mut opts = serde_json::Map::new();
                            for c in controls {
                                let values: Vec<Value> =
                                    c.choices.into_iter().map(|(v, _)| json!(v)).collect();
                                opts.insert(c.id, Value::Array(values));
                            }
                            entry["opts"] = Value::Object(opts);
                        }
                        entry
                    })
                    .collect();
                json!({"id": kind.id(), "models": compact_models})
            })
        })
        .collect();
    let harnesses = jobs
        .into_iter()
        .map(|j| {
            j.join()
                .map_err(|_| "Capability discovery failed".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(filter_capabilities(
        json!({
            "harnesses": harnesses,
            "runtimeModes": ["read-only", "supervised", "auto-accept-edits", "auto", "full-access"]
        }),
        search,
    ))
}

/// Filter `app_access::models_catalog` output by an optional substring query
/// across provider IDs, model IDs and model names.
pub fn filter_capabilities(mut catalog: Value, search: Option<&str>) -> Value {
    let Some(query) = search.map(str::trim).filter(|s| !s.is_empty()) else {
        return catalog;
    };
    let needle = query.to_ascii_lowercase();
    if let Some(harnesses) = catalog.get_mut("harnesses").and_then(Value::as_array_mut) {
        for harness in harnesses.iter_mut() {
            let provider_match = harness["id"]
                .as_str()
                .is_some_and(|id| id.to_ascii_lowercase().contains(&needle));
            if provider_match {
                continue;
            }
            if let Some(models) = harness.get_mut("models").and_then(Value::as_array_mut) {
                models.retain(|model| {
                    model["id"]
                        .as_str()
                        .is_some_and(|id| id.to_ascii_lowercase().contains(&needle))
                        || model["name"]
                            .as_str()
                            .is_some_and(|name| name.to_ascii_lowercase().contains(&needle))
                });
            }
        }
        harnesses.retain(|h| {
            h["id"]
                .as_str()
                .is_some_and(|id| id.to_ascii_lowercase().contains(&needle))
                || h["models"]
                    .as_array()
                    .is_some_and(|models| !models.is_empty())
        });
    }
    catalog
}

/// Build the initial turn prompt for a delegated child session.
/// The child receives only `task` (no parent history) plus brief boundaries.
pub fn child_prompt(request: &StartRequest) -> String {
    let scope = match request.isolation {
        Isolation::Shared => "Shared checkout; do not revert unrelated changes.",
        Isolation::Worktree => "Isolated Git worktree.",
    };
    format!(
        "{}\n\n<monocode_subagent role=\"{}\">\n{scope} Do not spawn subagents. Return a concise summary of findings, changes, and checks.\n</monocode_subagent>",
        request.task,
        request.role.as_str()
    )
}

/// Concise internal wake-up report delivered once to the parent when an async
/// delegated child settles.
pub fn completion_report(delegation: &Delegation) -> String {
    let target = match &delegation.model {
        Some(model) => format!("{}/{}", delegation.provider, model),
        None => delegation.provider.clone(),
    };
    let mut lines = vec![format!(
        "Subagent \"{}\" ({}, {}, {}, {}):",
        delegation.title,
        delegation.id,
        delegation.role.as_str(),
        target,
        delegation.state.as_str()
    )];
    if let Some(worktree) = &delegation.worktree {
        lines.push(format!(
            "Worktree: {} ({})",
            worktree.checkout,
            if worktree.branch.is_empty() {
                "detached"
            } else {
                &worktree.branch
            }
        ));
        if !delegation.changed_files.is_empty() {
            lines.push(format!("Changed: {}", delegation.changed_files.join(", ")));
        }
    }
    if let Some(summary) = delegation
        .summary
        .as_deref()
        .map(strip_status_prefix)
        .filter(|s| !s.is_empty())
    {
        lines.push(summary.to_owned());
    } else if let Some(error) = delegation.error.as_deref().filter(|s| !s.is_empty()) {
        lines.push(format!("Error: {error}"));
    }
    lines.join("\n")
}

/// Compact standing orchestration instructions (~70 tokens) for ordinary local
/// coding chats.
pub fn instructions(has_mcp: bool, cli: Option<&str>, defer_hint: bool) -> String {
    let transport = if has_mcp {
        if defer_hint {
            "MCP `monocode_delegate` (`orchestrator_capabilities`, `delegate_task`, `task_status`, `task_cancel`; load via ToolSearch if deferred)."
                .to_owned()
        } else {
            "MCP `monocode_delegate` (`orchestrator_capabilities`, `delegate_task`, `task_status`, `task_cancel`)."
                .to_owned()
        }
    } else if let Some(cli) = cli {
        let quoted = crate::app_access::shell_word(cli);
        format!("CLI `{quoted} delegate <capabilities|start|status|cancel> --json '{{...}}'`.",)
    } else {
        "Tools: `orchestrator_capabilities`, `delegate_task`, `task_status`, `task_cancel`."
            .to_owned()
    };
    format!(
        "<monocode_delegation>\n\
Ordinary coding needs no delegation. Prefer native subagents for same provider/model/checkout. Use `delegate_task` for another provider/model/options, background work, or `isolation:\"worktree\"`.\n\
{transport}\n\
- Call `orchestrator_capabilities` once before first `delegate_task`; never switch providers unasked.\n\
- Default `mode:\"async\"` (end turn; monoBOT wakes you on completion—never poll `task_status`). Use `mode:\"wait\"` (≤45s) only if needed now. Default `isolation:\"shared\"`; use `\"worktree\"` for parallel edits.\n\
- Omit `taskId` in `task_status` to list active delegates; use `task_cancel` to stop unneeded ones.\n\
</monocode_delegation>"
    )
}

/// Whether the environment carries both app bridge credentials and delegation
/// executable path.
pub fn configured(environment: &HashMap<String, String>) -> bool {
    ENV_KEYS.iter().all(|key| environment.contains_key(*key))
}

/// Claude Code `--mcp-config` stdio server entry, or `None` when delegation is
/// not enabled for this turn (e.g. delegated children, bots, remote, text-only).
pub fn mcp_server(environment: &HashMap<String, String>) -> Option<Value> {
    configured(environment).then(|| {
        json!({
            "type": "stdio",
            "command": environment[EXECUTABLE_VAR],
            "args": ["delegate-mcp"],
        })
    })
}

/// ACP `mcpServers` stdio server entry, with explicit env passthrough.
pub fn acp_server(environment: &HashMap<String, String>) -> Option<Value> {
    let server = mcp_server(environment)?;
    crate::mono::bridge::to_acp_mcp(MCP_SERVER, server, &ENV_KEYS, environment)
}

/// Codex `-c mcp_servers.monocode_delegate.*` overrides, pre-approved so Codex
/// auto-review never spends an extra model round-trip per delegation call.
pub fn configure_codex(command: &mut std::process::Command, environment: &HashMap<String, String>) {
    if let Some(server) = mcp_server(environment) {
        crate::mono::bridge::configure_codex_mcp(command, MCP_SERVER, &server, &ENV_KEYS);
    }
}

/// The 4 focused, low-token MCP tool definitions exposed by `monocode_delegate`.
pub fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "name": "orchestrator_capabilities",
            "description": "List installed harnesses, models, options, and runtimeModes. Call once before delegate_task.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "search": {"type": "string", "description": "Optional provider/model filter."}
                },
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false}
        }),
        json!({
            "name": "delegate_task",
            "description": "Launch one isolated coding subagent (receives only `task`, no parent history). Defaults: isolation=\"shared\", mode=\"async\" (wakes parent on finish).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "task": {"type": "string", "description": "Self-contained task instructions."},
                    "title": {"type": "string", "maxLength": 160},
                    "role": {"type": "string", "enum": ["implementation", "research", "review", "design", "test", "general"]},
                    "isolation": {"type": "string", "enum": ["shared", "worktree"]},
                    "mode": {"type": "string", "enum": ["async", "wait"]},
                    "timeoutMs": {"type": "integer", "minimum": 1000, "maximum": 45000},
                    "runtimeMode": {"type": "string", "enum": ["inherit", "read-only", "supervised", "auto-accept-edits", "auto", "full-access"]},
                    "target": {
                        "type": "object",
                        "properties": {
                            "provider": {"type": "string"},
                            "model": {"type": "string"},
                            "effort": {"type": "string"},
                            "options": {"type": "object"}
                        },
                        "additionalProperties": false
                    },
                    "clientRequestId": {"type": "string", "maxLength": 128}
                },
                "required": ["task"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        }),
        json!({
            "name": "task_status",
            "description": "Read one delegated task by taskId, or omit taskId to list this thread's delegated tasks. Do not poll in a loop.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "taskId": {"type": "string"}
                },
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "openWorldHint": false}
        }),
        json!({
            "name": "task_cancel",
            "description": "Cancel a running delegated task by taskId.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "taskId": {"type": "string"},
                    "reason": {"type": "string"},
                    "clientRequestId": {"type": "string", "maxLength": 128}
                },
                "required": ["taskId"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false}
        }),
    ]
}

fn dispatch_bridge(tool: &str, arguments: Value) -> Result<Value, String> {
    let action = match tool {
        "orchestrator_capabilities" | "capabilities" => "delegate.capabilities",
        "delegate_task" | "start" => "delegate.start",
        "task_status" | "status" => "delegate.status",
        "task_cancel" | "cancel" => "delegate.cancel",
        _ => return Err(format!("Unknown delegation tool \"{tool}\"")),
    };
    let input = match arguments {
        Value::Null => json!({}),
        other => other,
    };
    let request_id = input
        .get("clientRequestId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(crate::mono::new_id, str::to_owned);
    crate::mono::bridge::call(action.to_owned(), input, request_id)
}

fn mcp_response(request: Value) -> Option<Value> {
    let id = request.get("id")?.clone();
    let result = match request["method"].as_str().unwrap_or("") {
        "initialize" => Ok(json!({
            "protocolVersion": request["params"]["protocolVersion"].as_str().unwrap_or("2024-11-05"),
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": MCP_SERVER, "version": env!("CARGO_PKG_VERSION")}
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tool_definitions()})),
        "tools/call" => {
            let name = request["params"]["name"].as_str().unwrap_or("");
            let arguments = request["params"]["arguments"].clone();
            Ok(match dispatch_bridge(name, arguments) {
                Ok(value) => {
                    let failed = value.get("ok") == Some(&Value::Bool(false));
                    let payload = if failed {
                        value
                            .get("error")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .unwrap_or_else(|| value.to_string())
                    } else if let Some(result) = value.get("result") {
                        result.to_string()
                    } else {
                        value.to_string()
                    };
                    json!({"content":[{"type":"text","text":payload}],"isError":failed})
                }
                Err(error) => json!({"content":[{"type":"text","text":error}],"isError":true}),
            })
        }
        _ => Err(json!({"code": -32601, "message": "Method not found"})),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
    })
}

/// Runs before GUI initialization. stdout carries MCP JSON-RPC frames only.
pub fn mcp_stdio() -> Result<(), String> {
    crate::mono::bridge::serve_mcp_stdio(mcp_response)
}

/// CLI fallback (`monocode-gpui delegate ACTION [--json JSON | --input FILE|-]`)
/// for harnesses that do not attach stdio MCP servers.
pub fn client(args: &[String]) -> Result<Value, String> {
    let Some(action) = args.first() else {
        return Ok(json!({
            "ok": true,
            "result": {
                "usage": "monocode-gpui delegate <capabilities|start|status|cancel> [--json JSON | --input FILE|-]",
                "tools": tool_definitions()
            }
        }));
    };
    if matches!(action.as_str(), "help" | "--help" | "-h") {
        return Ok(json!({
            "ok": true,
            "result": {
                "usage": "monocode-gpui delegate <capabilities|start|status|cancel> [--json JSON | --input FILE|-]",
                "tools": tool_definitions()
            }
        }));
    }
    let (input, _) = crate::mono::bridge::parse_cli_json_args(&args[1..], false, "delegate")?;
    dispatch_bridge(action, input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_minimal_and_full_delegate_requests_with_t3_defaults() {
        let minimal =
            parse_start_request(&json!({"task": "Audit auth.rs for edge cases"})).unwrap();
        assert_eq!(minimal.isolation, Isolation::Shared);
        assert_eq!(minimal.mode, Mode::Async);
        assert_eq!(minimal.role, Role::General);
        assert_eq!(minimal.timeout_ms, MAX_WAIT_MS);
        assert_eq!(minimal.title, "Audit auth.rs for edge cases");
        assert!(minimal.runtime_mode.is_none());

        let full = parse_start_request(&json!({
            "task": "Write unit tests",
            "title": "Auth tests",
            "role": "test",
            "isolation": "worktree",
            "mode": "wait",
            "timeoutMs": 90_000,
            "runtimeMode": "auto-accept-edits",
            "target": {
                "provider": "codex",
                "model": "gpt-5.4",
                "effort": "high",
                "options": {"fast": true}
            },
            "clientRequestId": "req-123"
        }))
        .unwrap();
        assert_eq!(full.role, Role::Test);
        assert_eq!(full.isolation, Isolation::Worktree);
        assert_eq!(full.mode, Mode::Wait);
        assert_eq!(full.timeout_ms, MAX_WAIT_MS);
        assert_eq!(full.runtime_mode.as_deref(), Some("auto-accept-edits"));
        assert_eq!(full.target.provider.as_deref(), Some("codex"));
        assert_eq!(full.target.model.as_deref(), Some("gpt-5.4"));
        assert_eq!(
            full.target.options.get("effort").map(String::as_str),
            Some("high")
        );
        assert_eq!(
            full.target.options.get("fast").map(String::as_str),
            Some("true")
        );
        assert_eq!(full.client_request_id.as_deref(), Some("req-123"));
    }

    #[test]
    fn rejects_unknown_fields_and_invalid_values() {
        assert!(parse_start_request(&json!({})).is_err());
        assert!(parse_start_request(&json!({"task": "x", "bogus": 1})).is_err());
        assert!(parse_start_request(&json!({"task": "x", "isolation": "docker"})).is_err());
        assert!(parse_start_request(&json!({"task": "x", "mode": "poll"})).is_err());
        assert!(parse_start_request(&json!({"task": "x", "role": "boss"})).is_err());
        assert!(parse_task_id(&json!({}), "task_status").is_err());
        assert!(parse_task_id(&json!({"taskId": "del-1", "extra": 1}), "task_status").is_err());
        assert_eq!(
            parse_task_id(&json!({"taskId": "del-1", "reason": "done"}), "task_cancel").unwrap(),
            "del-1"
        );
    }

    #[test]
    fn filters_capabilities_by_provider_or_model_substring() {
        let catalog = json!({
            "harnesses": [
                {"id": "claude", "available": true, "models": [
                    {"id": "claude-opus-4-6", "name": "Opus 4.6"},
                    {"id": "claude-sonnet-4-6", "name": "Sonnet 4.6"}
                ]},
                {"id": "codex", "available": true, "models": [
                    {"id": "gpt-5.4", "name": "GPT-5.4"}
                ]}
            ]
        });
        let filtered = filter_capabilities(catalog.clone(), Some("sonnet"));
        assert_eq!(filtered["harnesses"].as_array().unwrap().len(), 1);
        assert_eq!(
            filtered["harnesses"][0]["models"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            filtered["harnesses"][0]["models"][0]["id"],
            "claude-sonnet-4-6"
        );

        let by_provider = filter_capabilities(catalog, Some("codex"));
        assert_eq!(by_provider["harnesses"].as_array().unwrap().len(), 1);
        assert_eq!(by_provider["harnesses"][0]["id"], "codex");
    }

    #[test]
    fn mcp_adapters_and_protocol_handshake_cover_claude_codex_and_acp() {
        let mut env = HashMap::new();
        assert!(mcp_server(&env).is_none());
        env.insert(
            crate::mono::bridge::ENDPOINT_VAR.into(),
            "127.0.0.1:4321".into(),
        );
        env.insert("MONOCODE_APP_TOKEN".into(), "tok".into());
        env.insert("MONOCODE_APP_SESSION".into(), "42".into());
        env.insert(EXECUTABLE_VAR.into(), "/app/monocode-gpui".into());

        let claude = mcp_server(&env).unwrap();
        assert_eq!(claude["args"], json!(["delegate-mcp"]));
        assert_eq!(claude["command"], "/app/monocode-gpui");

        let acp = acp_server(&env).unwrap();
        assert_eq!(acp["name"], MCP_SERVER);
        assert!(acp.get("type").is_none());
        assert_eq!(acp["env"].as_array().unwrap().len(), 4);

        let mut codex = std::process::Command::new("codex");
        configure_codex(&mut codex, &env);
        let args: Vec<String> = codex
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args
            .iter()
            .any(|a| a.contains("mcp_servers.monocode_delegate.command=")));
        assert!(
            args.iter()
                .any(|a| a
                    == r#"mcp_servers.monocode_delegate.default_tools_approval_mode="approve""#)
        );

        let init = mcp_response(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}))
            .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], MCP_SERVER);
        let list = mcp_response(json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(
            names,
            vec![
                "orchestrator_capabilities",
                "delegate_task",
                "task_status",
                "task_cancel"
            ]
        );
    }

    #[test]
    fn child_prompt_and_completion_report_stay_concise_and_clear() {
        let req = parse_start_request(&json!({
            "task": "Review parser.rs",
            "role": "review",
            "isolation": "shared"
        }))
        .unwrap();
        let prompt = child_prompt(&req);
        assert!(prompt.contains("Review parser.rs"));
        assert!(prompt.contains("Shared checkout"));
        assert!(prompt.contains("Do not spawn subagents"));

        assert_eq!(strip_status_prefix("Ready\nFound 1 bug."), "Found 1 bug.");
        assert_eq!(parse_optional_task_id(&json!({})).unwrap(), None);
        assert_eq!(
            parse_optional_task_id(&json!({"taskId": "del-7"}))
                .unwrap()
                .as_deref(),
            Some("del-7")
        );
        assert!(parse_optional_task_id(&json!({"extra": 1})).is_err());

        // Initialize does not duplicate standing instructions already in system prompt.
        let init = mcp_response(json!({"jsonrpc":"2.0","id":9,"method":"initialize","params":{}}))
            .unwrap();
        assert!(init["result"].get("instructions").is_none());
        assert!(instructions(true, None, true).contains("ToolSearch"));
        assert!(!instructions(true, None, false).contains("ToolSearch"));

        let del = Delegation {
            id: "del-1".into(),
            parent_session: 1,
            child_session: Some(2),
            title: "Review parser.rs".into(),
            task: "Review parser.rs".into(),
            role: Role::Review,
            isolation: Isolation::Worktree,
            provider: "codex".into(),
            model: Some("gpt-5.4".into()),
            state: WorkState::ResultAvailable,
            summary: Some("Found 1 off-by-one bug.".into()),
            worktree: Some(Worker {
                checkout: "/tmp/wt".into(),
                base: "abc".into(),
                branch: "monobot/swarm/del-1".into(),
            }),
            changed_files: vec!["src/parser.rs".into()],
            ..Default::default()
        };
        let report = completion_report(&del);
        assert!(report.contains("del-1"));
        assert!(report.contains("codex/gpt-5.4"));
        assert!(report.contains("Found 1 off-by-one bug."));
        assert!(report.contains("src/parser.rs"));
    }
}
