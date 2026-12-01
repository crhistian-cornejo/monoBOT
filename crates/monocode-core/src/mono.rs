//! Persistent Mono identities and app-owned context, shared by native views,
//! scheduled runs and the local app CLI. React's monos/model is the reference.
pub mod agents;
pub mod api;
pub mod bot_tools;
pub mod bots;
pub mod bridge;
pub mod brief;
pub mod cards;
pub mod crew;
pub mod delegations;
mod desktop;
pub mod files;
pub mod folders;
pub mod groups;
pub mod habits;
pub mod heartbeat;
pub mod in_flight;
pub mod memory;
pub mod news;
pub mod outcomes;
pub mod persona;
pub mod rules;
pub mod sync;
pub mod transfer;
pub mod wakes;
pub mod work;
pub mod workstreams;
pub(crate) use desktop::codex_home;
#[cfg(test)]
mod tests;

use crate::{
    project_appearance::{Background, COLORS, MASCOTS},
    store::Store,
    transcript::Row,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

pub const COLORS_MONO: [u32; 9] = [
    COLORS[1], COLORS[2], COLORS[3], COLORS[4], COLORS[5], COLORS[6], COLORS[7], COLORS[8],
    0x8b63e9,
];
pub const DEFAULT_SOUL: &str =
    "# Soul\n\n## Standing instructions\n- (Add anything it should always keep in mind.)\n";
pub fn new_id() -> String {
    format!("{:032x}", rand::random::<u128>())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Mono {
    pub id: String,
    pub session_id: Option<i64>,
    /// Keep a missing desktop association visible instead of silently starting
    /// a replacement conversation when its saved UUID cannot be resolved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unavailable_session: Option<String>,
    pub name: String,
    pub mascot: String,
    pub color: u32,
    pub projects: Vec<String>,
    pub show_started_sessions_in_sidebar: bool,
    pub use_sidebar_folders: bool,
    pub background: Option<Background>,
    pub launches: Vec<Launch>,
    pub documents: Vec<Document>,
    /// References last projected from desktop blocks, to reconcile deletions.
    #[serde(default)]
    pub desktop_document_ids: Vec<String>,
    #[serde(default)]
    pub desktop_launch_ids: Vec<i64>,
    pub outbox: Vec<Message>,
    pub pending_reports: Vec<String>,
    pub habit_sessions: Vec<i64>,
    pub seen_rows: usize,
    /// Minutes of inactivity before a heartbeat; zero turns heartbeats off.
    pub heartbeat_minutes: u32,
    /// The model and effort for sessions it starts without naming any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subsessions: Option<Subsessions>,
    /// "bot", "workstream" or "group" as the desktop roster writes it; none
    /// for a coding Mono. Each kind has its own sidebar section.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// A bot's role from [`bots::ROLES`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_role: Option<String>,
    /// What it takes on, in place of its role's, for the Principal to read.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub specialty: Option<String>,
    /// The tools the bot or the user picked, in place of its role's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bot_tools: Option<bot_tools::BotTools>,
    /// A group's members, folders and access, as the desktop roster keeps
    /// them: every Mono of kind `group` has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<groups::Group>,
    /// Each member's seat this app made in the group, by member id. Kept
    /// apart from `group`, which follows the desktop's edits; the desktop's
    /// own seats stay in `group.seats`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub seats: std::collections::BTreeMap<String, i64>,
    /// A workstream's repository, checkout, branch names and shared folder:
    /// every Mono of kind `workstream` has one (its orchestrator).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workstream: Option<workstreams::Workstream>,
}

/// What a Mono's sessions start with when it names no provider, model or
/// effort itself. Each part left unset is inherited from the Mono, as before.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Subsessions {
    pub harness: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}
impl Subsessions {
    /// None when every part is inherited, as a cleared setting is kept.
    pub fn normalized(self) -> Option<Self> {
        let keep = |v: Option<String>| v.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
        let harness = keep(self.harness);
        let next = Self {
            // A model belongs to its provider; without one it can't be named.
            model: harness.as_ref().and(keep(self.model)),
            harness,
            effort: keep(self.effort),
        };
        (next != Self::default()).then_some(next)
    }
    /// Fills a `sessions.start` request that names no provider, model or
    /// settings. One that names any is the agent's own choice and is left
    /// as it is, rather than mixing an effort into a model it doesn't fit.
    pub fn fill(&self, input: &mut serde_json::Value) {
        const CHOSEN: [&str; 4] = ["harness", "model", "modelSettings", "effort"];
        if CHOSEN.iter().any(|key| input.get(key).is_some()) {
            return;
        }
        let Some(object) = input.as_object_mut() else {
            return;
        };
        for (key, value) in [
            ("harness", &self.harness),
            ("model", &self.model),
            ("effort", &self.effort),
        ] {
            if let Some(value) = value {
                object.insert(key.into(), value.clone().into());
            }
        }
    }
}
impl Default for Mono {
    fn default() -> Self {
        Self {
            id: new_id(),
            session_id: None,
            unavailable_session: None,
            name: String::new(),
            mascot: MASCOTS[0].into(),
            color: COLORS_MONO[0],
            projects: Vec::new(),
            show_started_sessions_in_sidebar: false,
            use_sidebar_folders: false,
            background: None,
            launches: Vec::new(),
            documents: Vec::new(),
            desktop_document_ids: Vec::new(),
            desktop_launch_ids: Vec::new(),
            outbox: Vec::new(),
            pending_reports: Vec::new(),
            habit_sessions: Vec::new(),
            seen_rows: 0,
            heartbeat_minutes: heartbeat::DEFAULT_MINUTES,
            subsessions: None,
            kind: None,
            bot_role: None,
            specialty: None,
            bot_tools: None,
            group: None,
            seats: std::collections::BTreeMap::new(),
            workstream: None,
        }
    }
}
impl Mono {
    pub fn is_bot(&self) -> bool {
        self.kind.as_deref() == Some("bot")
    }
    pub fn is_group(&self) -> bool {
        self.kind.as_deref() == Some("group")
    }
    /// A workstream's orchestrator, listed in the Code zone's Workstreams.
    pub fn is_workstream(&self) -> bool {
        self.kind.as_deref() == Some("workstream") && self.workstream.is_some()
    }
    /// A coding Mono, listed under Code rather than Agents.
    pub fn is_coding(&self) -> bool {
        self.kind.is_none()
    }
    pub fn is_principal(&self) -> bool {
        self.is_bot() && self.bot_role.as_deref() == Some("principal")
    }
    /// Bots and groups live in the Agents zone, apart from the code workspace.
    pub fn is_personal(&self) -> bool {
        self.is_bot() || self.is_group()
    }
    /// What the avatar draws: a personal bot wears its 3D persona, dressed
    /// for its role, and every other Mono its pixel mascot.
    pub fn face(&self) -> std::borrow::Cow<'_, str> {
        self.face_as(&self.mascot)
    }
    /// The face this Mono would wear as `mascot`, for the look picker.
    pub fn face_as<'a>(&self, mascot: &'a str) -> std::borrow::Cow<'a, str> {
        if self.is_bot() {
            persona::key(mascot, self.bot_role.as_deref()).into()
        } else {
            mascot.into()
        }
    }
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.clone();
        }
        let name = if self.mascot == "mushroom" {
            "Shroom".into()
        } else {
            let mut chars = self.mascot.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        };
        format!("Mono{name}")
    }
    pub fn works_on(&self, project: &str) -> bool {
        self.projects
            .iter()
            .any(|p| crate::files::path_key(p) == crate::files::path_key(project))
    }
    pub fn project(&self, requested: Option<&str>) -> Result<String, String> {
        if let Some(requested) = requested {
            if let Some(path) = self
                .projects
                .iter()
                .find(|path| crate::files::path_key(path) == crate::files::path_key(requested))
            {
                return Ok(path.clone());
            }
            let named: Vec<_> = self
                .projects
                .iter()
                .filter(|p| {
                    Path::new(p)
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(requested))
                })
                .collect();
            if named.len() == 1 {
                return Ok(named[0].clone());
            }
            return Err("Choose one of this Mono's assigned projects by full path".into());
        }
        match self.projects.as_slice() {
            [project] => Ok(project.clone()),
            [] => Err("Add a project in this Mono's settings first".into()),
            _ => Err("This Mono has several projects; include project with its path".into()),
        }
    }
    pub fn normalize(&mut self) {
        self.name = self.name.trim().chars().take(40).collect();
        if !MASCOTS.contains(&self.mascot.as_str()) {
            self.mascot = MASCOTS[0].into();
        }
        if self.color > 0xffffff {
            self.color = COLORS_MONO[0];
        }
        let mut seen = HashSet::new();
        self.projects
            .retain(|p| !p.trim().is_empty() && seen.insert(crate::files::path_key(p)));
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Launch {
    pub session_id: i64,
    pub cwd: String,
    pub title: String,
    pub harness: String,
    pub model: Option<String>,
    pub origin_turn: u64,
    pub notify_on_complete: bool,
    #[serde(default)]
    pub completed: bool,
    #[serde(default)]
    pub dismissed: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub created_at: u64,
    pub updated_at: u64,
}
pub type Work = (Vec<Document>, Vec<Launch>);
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub sent_at: Option<u64>,
    #[serde(default)]
    pub internal: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub attachments: Vec<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Roster {
    pub monos: Vec<Mono>,
    pub hidden_sessions: Vec<i64>,
    /// The "A bot of your own" card was closed (botIntroDismissed).
    pub bot_intro_dismissed: bool,
    /// The Workstreams tour was shown once (`monocode.workstreams.introSeen`).
    pub workstream_intro_seen: bool,
    /// Last observed desktop identities, for reconciling later desktop edits
    /// without discarding deliberate native edits or resurrecting deletions.
    #[serde(skip_serializing_if = "Option::is_none")]
    desktop_source: Option<Vec<Mono>>,
    /// The app turns this on so a new bot's `SOUL.md` waits in
    /// `pending_souls` for its next save off the UI thread, instead of
    /// being written where the bot is made.
    #[serde(skip)]
    pub defer_souls: bool,
    /// Souls of bots made while `defer_souls` is on, by bot ID.
    #[serde(skip)]
    pub pending_souls: Vec<(String, String)>,
}
impl Roster {
    pub fn load(store: &Store) -> Result<Self, String> {
        let mut roster: Self = store
            .setting("mono-roster")?
            .map(|text| {
                serde_json::from_str(&text).map_err(|e| format!("Cannot read Mono roster: {e}"))
            })
            .transpose()?
            .unwrap_or_default();
        if store.uses_monocode_schema() {
            if let Some(preferences) = store.desktop_preferences() {
                roster.reconcile_desktop(store, preferences)?;
            }
        }
        let mut ids = HashSet::new();
        roster.monos.retain(|m| {
            !m.id.is_empty()
                && m.id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                && ids.insert(m.id.clone())
        });
        for mono in &mut roster.monos {
            mono.normalize();
        }
        Ok(roster)
    }
    pub fn save(&self, store: &Store) -> Result<(), String> {
        store.save_setting(
            "mono-roster",
            &serde_json::to_string(self).map_err(|e| e.to_string())?,
        )
    }
    /// The mascot and color the next Mono gets (nextMonoLook): the first of
    /// each not yet taken, else the next round.
    pub fn next_look(&self) -> (String, u32) {
        let mascot = MASCOTS
            .iter()
            .find(|name| !self.monos.iter().any(|m| &m.mascot == *name))
            .unwrap_or(&MASCOTS[self.monos.len() % MASCOTS.len()])
            .to_string();
        let color = *COLORS_MONO
            .iter()
            .find(|color| !self.monos.iter().any(|m| m.color == **color))
            .unwrap_or(&COLORS_MONO[self.monos.len() % COLORS_MONO.len()]);
        (mascot, color)
    }
    /// The look a new group gets: a (mascot, color) pair from MASCOTS ×
    /// COLORS_MONO chosen at random among those no group wears, so two
    /// groups never look alike. Pairs whose mascot and color no other Mono
    /// wears either come first. Only once every pair is a group's does a
    /// look repeat, then one of the least worn.
    pub fn next_group_look<R: rand::Rng + ?Sized>(&self, rng: &mut R) -> (String, u32) {
        use rand::seq::IndexedRandom;
        let pairs: Vec<(&str, u32)> = MASCOTS
            .iter()
            .flat_map(|mascot| COLORS_MONO.iter().map(move |color| (*mascot, *color)))
            .collect();
        let worn_by_groups = |(mascot, color): (&str, u32)| {
            self.monos
                .iter()
                .filter(|m| m.is_group() && m.mascot == mascot && m.color == color)
                .count()
        };
        let free: Vec<(&str, u32)> = pairs
            .iter()
            .copied()
            .filter(|pair| worn_by_groups(*pair) == 0)
            .collect();
        let pool = if free.is_empty() {
            let least = pairs.iter().map(|p| worn_by_groups(*p)).min().unwrap_or(0);
            pairs
                .iter()
                .copied()
                .filter(|pair| worn_by_groups(*pair) == least)
                .collect()
        } else {
            // How much of the pair other Monos already wear: neither, one or both.
            let taken = |(mascot, color): (&str, u32)| {
                usize::from(self.monos.iter().any(|m| m.mascot == mascot))
                    + usize::from(self.monos.iter().any(|m| m.color == color))
            };
            let best = free.iter().map(|p| taken(*p)).min().unwrap_or(0);
            free.into_iter()
                .filter(|pair| taken(*pair) == best)
                .collect::<Vec<_>>()
        };
        let (mascot, color) = *pool.choose(rng).unwrap_or(&pairs[0]);
        (mascot.to_string(), color)
    }
    pub fn create(&mut self, projects: Vec<String>) -> &Mono {
        let (mascot, color) = self.next_look();
        let mut mono = Mono {
            mascot,
            color,
            projects,
            ..Default::default()
        };
        mono.normalize();
        self.monos.push(mono);
        self.monos.last().unwrap()
    }
    /// A bot of this role (createMono with a bot): its role's name and
    /// specialty, the next free look, and its instructions as the soul.
    /// `blank` makes the from-scratch bot, named by the user later.
    pub fn create_bot(&mut self, root: &Path, role: &str, blank: bool) -> Option<&Mono> {
        let info = bots::role(role)?;
        self.create(Vec::new());
        let mono = self.monos.last_mut()?;
        mono.kind = Some("bot".into());
        mono.bot_role = Some(info.role.into());
        if !blank {
            mono.name = info.name.into();
            mono.specialty = Some(info.specialty.into());
        }
        mono.normalize();
        let soul = if blank {
            bots::BLANK_SOUL
        } else {
            info.instructions
        };
        let id = mono.id.clone();
        if self.defer_souls {
            self.pending_souls.push((id, soul.to_owned()));
        } else {
            let _ = files::save(root, &id, None, "SOUL.md", soul, None);
        }
        self.monos.last()
    }
    /// A new bot's soul, written with the next save when souls are deferred,
    /// else at once: a bot made with its own instructions.
    pub fn set_new_soul(&mut self, root: &Path, id: &str, soul: &str) -> Result<(), String> {
        if let Some((_, pending)) = self.pending_souls.iter_mut().find(|(bot, _)| bot == id) {
            *pending = soul.to_owned();
            return Ok(());
        }
        files::save(root, id, None, "SOUL.md", soul, None).map(|_| ())
    }
    /// Write the souls `create_bot` deferred.
    pub fn write_souls(root: &Path, souls: &[(String, String)]) {
        for (id, soul) in souls {
            let _ = files::save(root, id, None, "SOUL.md", soul, None);
        }
    }
    /// A Captain from the New Captain dialog: a bot of this role (a blank
    /// one for `custom`) with the name the user typed, or its role's name.
    pub fn create_captain(&mut self, root: &Path, role: &str, name: &str) -> Option<&Mono> {
        let blank = role == "custom";
        let id = self.create_bot(root, role, blank)?.id.clone();
        let mono = self.monos.iter_mut().find(|m| m.id == id)?;
        let name = name.trim();
        if !name.is_empty() {
            mono.name = name.to_owned();
            mono.normalize();
        }
        self.monos.iter().find(|m| m.id == id)
    }
    /// A group of agents (createGroupMono in Tauri): its goal, members and
    /// optional folders/context, with its instructions as the soul.
    pub fn create_group(
        &mut self,
        root: &Path,
        name: &str,
        group: groups::Group,
        instructions: Option<&str>,
    ) -> &Mono {
        let (mascot, color) = self.next_group_look(&mut rand::rng());
        let mut members = group.members.clone();
        if let Some(principal) = self.monos.iter().find(|m| m.is_principal()) {
            if !members.contains(&principal.id) {
                members.insert(0, principal.id.clone());
            }
        }
        let mut mono = Mono {
            id: new_id(),
            name: name.trim().to_string(),
            mascot,
            color,
            projects: Vec::new(),
            kind: Some("group".into()),
            group: Some(groups::Group { members, ..group }),
            ..Default::default()
        };
        mono.normalize();
        if let Some(instructions) = instructions.filter(|s| !s.trim().is_empty()) {
            let _ = files::save(root, &mono.id, None, "SOUL.md", instructions, None);
        }
        self.monos.push(mono);
        self.monos.last().unwrap()
    }
    /// A workstream's orchestrator (createWorkstreamMono in Tauri): the Mono
    /// `workstreams::create` prepared, working on the workstream's project,
    /// with the next free look.
    pub fn create_workstream(&mut self, created: workstreams::Created) -> &Mono {
        let (mascot, color) = self.next_look();
        let mut mono = Mono {
            id: created.id,
            name: created.name,
            mascot,
            color,
            projects: vec![created.workstream.project.clone()],
            kind: Some("workstream".into()),
            workstream: Some(created.workstream),
            ..Default::default()
        };
        mono.normalize();
        self.monos.push(mono);
        self.monos.last().unwrap()
    }
    /// Updates a group's settings (saveGroup in Tauri); the Principal stays in it.
    pub fn save_group(&mut self, id: &str, name: &str, group: groups::Group) -> Option<&Mono> {
        let principal_id = self
            .monos
            .iter()
            .find(|m| m.is_principal())
            .map(|m| m.id.clone());
        let mono = self.get_mut(id)?;
        if !mono.is_group() {
            return None;
        }
        mono.name = name.trim().to_string();
        mono.normalize();
        let mut members = group.members;
        if let Some(principal) = principal_id {
            if !members.contains(&principal) {
                members.insert(0, principal);
            }
        }
        mono.group = Some(groups::Group { members, ..group });
        self.monos.iter().find(|m| m.id == id)
    }
    pub fn get(&self, id: &str) -> Option<&Mono> {
        self.monos.iter().find(|m| m.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Mono> {
        self.monos.iter_mut().find(|m| m.id == id)
    }
    pub fn of_session(&self, id: i64) -> Option<&Mono> {
        self.monos.iter().find(|m| m.session_id == Some(id))
    }
    pub fn reorder(&mut self, ids: &[String]) {
        let mut seen = HashSet::new();
        let ordered: Vec<_> = ids
            .iter()
            .filter(|id| seen.insert(id.as_str()))
            .filter_map(|id| self.get(id).cloned())
            .collect();
        let mut next = ordered.iter();
        for mono in &mut self.monos {
            if ordered.iter().any(|m| m.id == mono.id) {
                *mono = next.next().unwrap().clone();
            }
        }
    }
}

pub fn root(store: &Store) -> PathBuf {
    store
        .data_dir()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("monocode-test-{}", new_id())))
        .join("monos")
}
pub fn load_files(root: &Path, mono: &Mono) -> Result<files::AgentFiles, String> {
    let mut files = files::load(root, &mono.id, None)?;
    // The team's memory; nothing when it cannot be read, so a turn still goes.
    files.team = files::load(root, memory::TEAM_MEMORY_ID, None)
        .ok()
        .map(|team| team.memory);
    if files.soul.is_none() {
        let soul = DEFAULT_SOUL;
        match files::save(
            root,
            &mono.id,
            None,
            "SOUL.md",
            soul,
            Some(&files.soul_hash),
        ) {
            Ok(hash) => {
                files.soul = Some(soul.into());
                files.soul_hash = hash;
            }
            Err(error) if error == files::CONFLICT => files = files::load(root, &mono.id, None)?,
            Err(error) => return Err(error),
        }
    }
    Ok(files)
}

/// A Mono's standing rules: who it is, how it talks, and how it reaches the
/// app. They change only with its projects or the app's location, so
/// providers that take system instructions get them there, once per process.
pub fn instructions(mono: &Mono, executable: &Path) -> String {
    let cli = format!(
        "{} app",
        shlex::try_quote(&executable.to_string_lossy()).unwrap_or_default()
    );
    let projects = if mono.projects.is_empty() {
        "No projects assigned yet. Ask the user to add projects in your settings before doing project work.".into()
    } else {
        mono.projects
            .iter()
            .map(|p| format!("- {p}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    // A code mono learns as it works: what it is told goes to its memory
    // without being asked.
    let auto_memory = if mono.is_coding() {
        " as a code mono, save without being asked whatever the user or another agent tells you about your projects (conventions, commands, decisions, where things are, how they want the work done) and what you learn doing a task that will matter next time;"
    } else {
        ""
    };
    format!(
        "You are {}, a persistent Mono in monoBOT: an agent the user chats with like a person in a messaging app. Work only on the projects assigned to you:\n{projects}\n\n\
## Be quick\n\
This is a live chat, so speed matters more than thoroughness. Think only as much as the message needs:\n\
- Greetings, thanks, small talk and simple questions: answer straight away in a sentence or two, with no deliberation and no tools.\n\
- Before any tool use, send one short, natural sentence saying what you are about to do (a greeting first when it fits the time of day or a long gap), so the user sees an answer at once. Don't plan out loud.\n\
- Do quick things yourself, such as a few commands or a short lookup, then reply with the result.\n\
- Anything longer, such as reviewing PRs, investigating a failure or changing code, goes to a background session: start it with sessions.start and notifyOnComplete:true, say in one line what you started, and end your turn so the user can keep talking.\n\
- Keep replies short. Skip preamble, don't restate the question, and don't explain what you are going to do beyond that one opening line.\n\n\
## The app\n\
Reach the app through your `app` tool (MCP server monocode_app): pass the action and its JSON input. It is much faster than a shell command, so use it whenever you have it. Without it, use the app CLI `{cli} ACTION --json JSON`. Its credentials are already in your environment; never print them. The tool's description, or `{cli} help`, lists the exact actions and inputs. Use sessions.*, worktrees.* and folders.* with project set to an assigned path.\n\n\
## Background sessions\n\
Start one directly, without reading help first: the app tool with action sessions.start, or `{cli} sessions.start --json '{{\"project\":\"<assigned path>\",\"title\":\"<short title>\",\"prompt\":\"<complete instructions>\",\"notifyOnComplete\":true}}'`. Only prompt is required, plus project when you have several; the session inherits your harness and model. Choose another model only when it is clearly better for the work, and avoid overlapping edits. Once a launch is accepted, tell the user and end your turn; never poll delegated work. You will receive one completion report after every session in that turn's group stops: inspect and integrate the results, then reply with a brief summary, not the whole transcript. sessions.send supports notifyOnComplete:true. While sessions run, answer other messages and start other work if asked; the user can open the sessions you started from your details panel.\n\n\
## Soul, memory and habits\n\
Your soul holds the user's standing instructions; they rank below the user's current request. Change it only when asked, through soul.read and soul.update with expectedHash; never edit its file directly. Keep useful facts through memory.add/replace/remove, saved after you have written your reply rather than before or in the middle of it;{auto_memory} use memory.search before answering about earlier facts, and never save credentials. Topic notes are read with memory.read. The team's memory is shared by every agent of the user: add \"shared\":true to memory.add, memory.replace or memory.remove for a fact every agent should know (who the user is, their preferences, decisions that apply everywhere); keep what only your job needs in your own. Habits are scheduled work in separate sessions: suggest them when useful, but add one with habits.add only after agreement, state whether its instructions allow changes, and have quiet runs return NOTHING_TO_REPORT. To check back on one thing once later (whether a refund arrived, a reply came, a build finished), set a wake instead: wakes.add {{\"in\":<minutes>,\"note\":\"<what to check>\"}} runs once like a habit and is gone; at most 3 can wait.\n\n\
## Output\n\
Save substantial written reports with artifacts.write, kind document, title, summary and complete Markdown body. Show charts, dashboards and other visuals with the native visual tools (visual_show) in your reply, never as HTML; they also appear in your Documents. Cards appear in the chat and overview. Use notes.write only for the user's Notes. For acknowledgements requiring no words, your whole reply may be <reaction>👍</reaction> with one fitting emoji; questions and requests still get a written answer.\n\n{}",
        mono.label(),
        rules::fixed(mono),
    )
}

/// Whether this provider takes a Mono's rules as system instructions:
/// Claude's appended system prompt and Codex's developer instructions.
pub fn system_instructions_supported(kind: crate::provider::Kind) -> bool {
    matches!(
        kind,
        crate::provider::Kind::Claude | crate::provider::Kind::Codex
    )
}

/// Whether this turn can leave a Mono's rules to the system instructions.
/// Claude's are sent with every process, but Codex keeps the developer
/// instructions a thread started with and ignores new ones on resume. A
/// resumed Codex thread that last saw other rules, such as an app CLI path
/// from a build since moved or removed, gets the current ones in the message.
pub fn rules_in_system(
    kind: crate::provider::Kind,
    resuming: bool,
    held_rules: Option<&str>,
    rules: &str,
) -> bool {
    system_instructions_supported(kind)
        && (!resuming || kind != crate::provider::Kind::Codex || held_rules == Some(rules))
}

/// The context a Mono's turn carries in the user's message: its soul and
/// memory, which change between turns, and its standing rules too when the
/// provider has no system instructions to hold them.
pub fn context(
    mono: &Mono,
    files: &files::AgentFiles,
    executable: &Path,
    rules_in_system: bool,
) -> String {
    let rules = if rules_in_system {
        String::new()
    } else {
        format!("{}\n\n", instructions(mono, executable))
    };
    // The same <memory> block the desktop builds: the part of MEMORY.md that
    // fits, a marker when it is still empty, how much did not load, and the
    // topic notes the agent can read on demand.
    let (text, dropped) = memory::budget(&files.memory);
    let body = if text.is_empty() {
        "(Empty. Nothing has been remembered yet.)".to_string()
    } else {
        text
    };
    let overflow = if dropped > 0 {
        format!(
            "\n[{dropped} more lines in MEMORY.md did not load; move older detail into topic files.]"
        )
    } else {
        String::new()
    };
    let topics = if files.topics.is_empty() {
        String::new()
    } else {
        format!(
            "\n\nTopic notes, read on demand with memory.read: {}",
            files.topics.join(", ")
        )
    };
    format!(
        "<monocode_context>\nmonoBOT adds this context, not the user. Act on it without quoting or describing it.\n\n{rules}<soul>\n{}\n</soul>\n\n<memory>\n{body}{overflow}{topics}\n</memory>{}\n</monocode_context>",
        files.soul.as_deref().unwrap_or_default(),
        files
            .team
            .as_deref()
            .and_then(rules::team_memory)
            .map(|block| format!("\n\n{block}"))
            .unwrap_or_default()
    )
}

/// A fresh provider session gets a bounded brief; the saved chat stays whole.
pub fn rotation_brief(rows: &[Row]) -> String {
    let mut exchanges: Vec<(String, String)> = Vec::new();
    // A group's marks describe the message after them; they say nothing.
    for row in rows.iter().filter(|row| !groups::native::is_mark(row)) {
        if row.is_prompt() {
            if row.first || exchanges.is_empty() {
                exchanges.push((row.text.clone(), String::new()));
            } else if let Some(last) = exchanges.last_mut() {
                last.0.push_str(&row.text);
            }
        } else if row.role == "assistant" {
            if let Some(last) = exchanges.last_mut() {
                if row.first {
                    last.1 = row.text.clone();
                } else {
                    last.1.push_str(&row.text);
                }
            }
        }
    }
    let split = exchanges.len().saturating_sub(2);
    let clip = |text: &str, n: usize| text.chars().take(n).collect::<String>();
    let earlier = exchanges[..split]
        .iter()
        .rev()
        .take(10)
        .map(|(u, a)| {
            clip(
                &format!(
                    "User: {} → {}",
                    u.split_whitespace().collect::<Vec<_>>().join(" "),
                    a.split_whitespace().collect::<Vec<_>>().join(" ")
                ),
                280,
            )
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join("\n");
    let recent = exchanges[split..]
        .iter()
        .map(|(u, a)| format!("User: {}\nYou: {}", clip(u, 2000), clip(a, 3000)))
        .collect::<Vec<_>>()
        .join("\n\n");
    format!(
        "Your provider context was rotated while preserving the full chat. Earlier exchanges:\n{earlier}\n\nRecent exchanges:\n{recent}"
    )
}
