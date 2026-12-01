//! "In flight": the work the Captains are tracking right now, in one list.
//! The sessions they launched that still run or wait on the user, their
//! open pull requests and ship cards, the requests they sent other agents
//! and are still waiting on, and the habits running at the moment.
//!
//! Everything here is pure: the app passes what it already has in memory
//! and gets back a sorted list to paint. Nothing reads the disk.
use super::delegations::Delegation;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Session,
    PullRequest,
    Ship,
    Delegation,
    Habit,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::PullRequest => "Pull request",
            Self::Ship => "Ship",
            Self::Delegation => "Delegation",
            Self::Habit => "Habit",
        }
    }
}

/// Where the item stands. `NeedsYou` sorts first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum State {
    NeedsYou,
    Failing,
    Working,
    Waiting,
    Open,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "Needs you",
            Self::Failing => "Checks failing",
            Self::Working => "Working",
            Self::Waiting => "Awaiting reply",
            Self::Open => "Open",
        }
    }
}

/// What clicking the item opens.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Session(i64),
    /// A card from the Captain's chat (`pr` or `ship`), as it was saved.
    Card(Value),
    /// The Captain that was asked, by id.
    Agent(String),
    Habit(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct InFlightItem {
    /// The Captain's id.
    pub captain: String,
    pub captain_name: String,
    pub kind: Kind,
    pub title: String,
    pub state: State,
    /// When it started or last moved; 0 when unknown.
    pub since_ms: u64,
    pub target: Target,
}

impl InFlightItem {
    /// A stable key for the item, for element ids.
    pub fn key(&self) -> String {
        match &self.target {
            Target::Session(id) => format!("session-{id}"),
            Target::Card(card) => format!(
                "card-{}",
                card["id"]
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| card_key(card))
            ),
            Target::Agent(id) => format!("agent-{}-{}", self.captain, id),
            Target::Habit(id) => format!("habit-{id}"),
        }
    }
}

/// A session a Captain launched, with the live state the app computed
/// (`working`, `input`, `done`…, as `launch_views` names it).
pub struct LaunchInput<'a> {
    pub captain: &'a str,
    pub session_id: i64,
    pub title: &'a str,
    pub state: &'a str,
    pub since_ms: u64,
}

/// A card row from a Captain's chat.
pub struct CardInput<'a> {
    pub captain: &'a str,
    pub card: &'a Value,
    pub sent_at: u64,
}

/// A habit running now.
pub struct HabitInput<'a> {
    pub captain: &'a str,
    pub habit_id: &'a str,
    pub name: &'a str,
    pub since_ms: u64,
}

#[derive(Default)]
pub struct Sources<'a> {
    /// Captain names by id.
    pub names: HashMap<&'a str, &'a str>,
    pub launches: Vec<LaunchInput<'a>>,
    pub cards: Vec<CardInput<'a>>,
    pub delegations: &'a [Delegation],
    /// The delegations whose asker still waits on the answer.
    pub pending: HashSet<&'a str>,
    pub habits: Vec<HabitInput<'a>>,
}

fn card_key(card: &Value) -> String {
    match (card["repo"].as_str(), card["number"].as_u64()) {
        (repo, Some(number)) => format!("{}#{number}", repo.unwrap_or_default()),
        _ => card["url"]
            .as_str()
            .or_else(|| card["title"].as_str())
            .unwrap_or_default()
            .to_owned(),
    }
}

fn word(value: &Value) -> Option<String> {
    value.as_str().map(|s| s.trim().to_ascii_lowercase())
}

/// Aggregates a ship card's `checks`: a word ("passing", "failing",
/// "pending"), a list of checks with a `state`/`conclusion`/`status`, or
/// counts (`{failed, pending, passed}`). None when there are none.
pub fn checks_state(checks: &Value) -> Option<State> {
    const FAILED: [&str; 6] = [
        "failing",
        "failed",
        "failure",
        "error",
        "cancelled",
        "timed_out",
    ];
    const RUNNING: [&str; 6] = [
        "pending",
        "running",
        "queued",
        "in_progress",
        "waiting",
        "expected",
    ];
    let classify = |s: &str| {
        if FAILED.contains(&s) {
            Some(State::Failing)
        } else if RUNNING.contains(&s) {
            Some(State::Working)
        } else {
            Some(State::Open)
        }
    };
    match checks {
        Value::String(s) => classify(&s.trim().to_ascii_lowercase()),
        Value::Array(list) if !list.is_empty() => list
            .iter()
            .filter_map(|check| {
                ["conclusion", "state", "status"]
                    .iter()
                    .find_map(|key| word(&check[*key]).filter(|s| !s.is_empty()))
                    .or_else(|| word(check))
            })
            .filter_map(|s| classify(&s))
            .min(),
        Value::Object(counts) => {
            let n = |key: &str| counts.get(key).and_then(Value::as_u64).unwrap_or(0);
            if n("failed") + n("failing") > 0 {
                Some(State::Failing)
            } else if n("pending") + n("running") > 0 {
                Some(State::Working)
            } else if n("passed") + n("passing") > 0 {
                Some(State::Open)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Whether a `pr` or `ship` card still tracks something open, and how it stands.
pub fn card_state(card: &Value) -> Option<State> {
    let closed = ["merged", "closed", "shipped", "done", "dismissed"];
    let status = word(&card["state"]).or_else(|| word(&card["status"]));
    if status.as_deref().is_some_and(|s| closed.contains(&s)) || card["dismissed"] == true {
        return None;
    }
    match card["type"].as_str()? {
        "pr" => Some(State::Open),
        "ship" => Some(checks_state(&card["checks"]).unwrap_or(State::Open)),
        _ => None,
    }
}

fn card_title(card: &Value) -> String {
    if let Some(title) = card["title"].as_str().filter(|t| !t.trim().is_empty()) {
        return title.to_owned();
    }
    match (card["repo"].as_str(), card["number"].as_u64()) {
        (Some(repo), Some(n)) => format!("{repo} #{n}"),
        (None, Some(n)) => format!("Pull request #{n}"),
        _ => "Pull request".into(),
    }
}

fn delegation_title(text: &str, to: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        short.push('…');
    }
    format!("{to}: {short}")
}

/// The sorted list: what needs the user first, then failing checks, work
/// running, waits and open items; newest first within each.
pub fn build(sources: &Sources) -> Vec<InFlightItem> {
    let name = |id: &str| {
        sources
            .names
            .get(id)
            .copied()
            .filter(|n| !n.is_empty())
            .unwrap_or("Captain")
            .to_owned()
    };
    let mut items = Vec::new();
    for launch in &sources.launches {
        let state = match launch.state {
            "input" => State::NeedsYou,
            "working" => State::Working,
            _ => continue,
        };
        items.push(InFlightItem {
            captain: launch.captain.into(),
            captain_name: name(launch.captain),
            kind: Kind::Session,
            title: if launch.title.trim().is_empty() {
                "Agent session".into()
            } else {
                launch.title.into()
            },
            state,
            since_ms: launch.since_ms,
            target: Target::Session(launch.session_id),
        });
    }
    // The newest card about each pull request speaks for it: a later card
    // saying it merged closes an earlier one that said it was open.
    let mut cards: Vec<&CardInput> = sources.cards.iter().collect();
    cards.sort_by_key(|c| std::cmp::Reverse(c.sent_at));
    let mut seen = HashSet::new();
    for card in cards {
        let kind = match card.card["type"].as_str() {
            Some("pr") => Kind::PullRequest,
            Some("ship") => Kind::Ship,
            _ => continue,
        };
        if !seen.insert((card.captain, card_key(card.card))) {
            continue;
        }
        let Some(state) = card_state(card.card) else {
            continue;
        };
        items.push(InFlightItem {
            captain: card.captain.into(),
            captain_name: name(card.captain),
            kind,
            title: card_title(card.card),
            state,
            since_ms: card.sent_at,
            target: Target::Card(card.card.clone()),
        });
    }
    for delegation in sources.delegations {
        if delegation.reply.is_some() || !sources.pending.contains(delegation.id.as_str()) {
            continue;
        }
        items.push(InFlightItem {
            captain: delegation.from.clone(),
            captain_name: name(&delegation.from),
            kind: Kind::Delegation,
            title: delegation_title(&delegation.message, &name(&delegation.to)),
            state: State::Waiting,
            since_ms: delegation.at,
            target: Target::Agent(delegation.to.clone()),
        });
    }
    for habit in &sources.habits {
        items.push(InFlightItem {
            captain: habit.captain.into(),
            captain_name: name(habit.captain),
            kind: Kind::Habit,
            title: if habit.name.trim().is_empty() {
                "Habit".into()
            } else {
                habit.name.into()
            },
            state: State::Working,
            since_ms: habit.since_ms,
            target: Target::Habit(habit.habit_id.into()),
        });
    }
    items.sort_by(|a, b| {
        a.state
            .cmp(&b.state)
            .then(b.since_ms.cmp(&a.since_ms))
            .then_with(|| a.title.cmp(&b.title))
    });
    items
}

/// How long ago, compactly: "now", "4m", "3h", "2d".
pub fn age(since_ms: u64, now_ms: u64) -> String {
    if since_ms == 0 {
        return String::new();
    }
    let minutes = now_ms.saturating_sub(since_ms) / 60_000;
    match minutes {
        0 => "now".into(),
        m if m < 60 => format!("{m}m"),
        m if m < 60 * 24 => format!("{}h", m / 60),
        m => format!("{}d", m / (60 * 24)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn delegation(id: &str, from: &str, to: &str, at: u64, reply: Option<&str>) -> Delegation {
        Delegation {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            message: "Find   the\ninvoice".into(),
            at,
            reply: reply.map(str::to_owned),
        }
    }

    #[test]
    fn in_flight_lists_running_work_sorted_by_urgency_then_age() {
        let pr_open = json!({"type":"pr","id":"c1","repo":"o/r","number":4,"state":"OPEN","title":"Fix login"});
        let pr_old = json!({"type":"pr","id":"c0","repo":"o/r","number":4,"state":"OPEN"});
        let merged = json!({"type":"pr","id":"c2","repo":"o/r","number":5,"state":"MERGED"});
        let ship = json!({"type":"ship","id":"s1","title":"Release 1.2","repo":"o/r","number":9,"checks":[{"conclusion":"success"},{"conclusion":"failure"}]});
        let note = json!({"type":"choices","options":["a"]});
        let delegations = vec![
            delegation("d1", "p", "b", 50, None),
            delegation("d2", "p", "b", 60, Some("done")),
            delegation("d3", "p", "b", 70, None),
        ];
        let sources = Sources {
            names: HashMap::from([("p", "Principal"), ("b", "Bookkeeper")]),
            launches: vec![
                LaunchInput {
                    captain: "p",
                    session_id: 1,
                    title: "Build",
                    state: "working",
                    since_ms: 10,
                },
                LaunchInput {
                    captain: "p",
                    session_id: 2,
                    title: "Ask",
                    state: "input",
                    since_ms: 5,
                },
                LaunchInput {
                    captain: "p",
                    session_id: 3,
                    title: "Old",
                    state: "done",
                    since_ms: 99,
                },
            ],
            cards: vec![
                CardInput {
                    captain: "p",
                    card: &pr_old,
                    sent_at: 1,
                },
                CardInput {
                    captain: "p",
                    card: &pr_open,
                    sent_at: 20,
                },
                CardInput {
                    captain: "p",
                    card: &merged,
                    sent_at: 30,
                },
                CardInput {
                    captain: "b",
                    card: &ship,
                    sent_at: 40,
                },
                CardInput {
                    captain: "b",
                    card: &note,
                    sent_at: 45,
                },
            ],
            delegations: &delegations,
            // d3 is no longer awaited (the app restarted): it is left out.
            pending: HashSet::from(["d1", "d2"]),
            habits: vec![HabitInput {
                captain: "b",
                habit_id: "h1",
                name: "Report",
                since_ms: 80,
            }],
        };
        let items = build(&sources);
        let titles: Vec<_> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Ask",
                "Release 1.2",
                "Report",
                "Build",
                "Bookkeeper: Find the invoice",
                "Fix login"
            ]
        );
        assert_eq!(items[0].state, State::NeedsYou);
        assert_eq!(items[0].target, Target::Session(2));
        assert_eq!(items[1].state, State::Failing);
        assert_eq!(items[1].captain_name, "Bookkeeper");
        assert_eq!(items[4].target, Target::Agent("b".into()));
        assert_eq!(items[5].kind, Kind::PullRequest);
        assert_eq!(items[5].key(), "card-c1");
    }

    #[test]
    fn in_flight_card_states_follow_their_status_and_checks() {
        assert_eq!(card_state(&json!({"type":"pr","state":"CLOSED"})), None);
        assert_eq!(
            card_state(&json!({"type":"pr","state":"OPEN"})),
            Some(State::Open)
        );
        assert_eq!(
            card_state(&json!({"type":"ship","checks":"pending"})),
            Some(State::Working)
        );
        assert_eq!(
            card_state(&json!({"type":"ship","checks":{"passed":3,"failed":0}})),
            Some(State::Open)
        );
        assert_eq!(
            card_state(&json!({"type":"ship","checks":{"failed":1}})),
            Some(State::Failing)
        );
        assert_eq!(card_state(&json!({"type":"ship","status":"shipped"})), None);
        assert_eq!(card_state(&json!({"type":"session"})), None);
        assert_eq!(checks_state(&json!([])), None);
    }

    #[test]
    fn in_flight_age_is_compact() {
        assert_eq!(age(0, 5), "");
        assert_eq!(age(1_000, 30_000), "now");
        assert_eq!(age(1, 5 * 60_000 + 1), "5m");
        assert_eq!(age(1, 3 * 3_600_000 + 1), "3h");
        assert_eq!(age(1, 49 * 3_600_000 + 1), "2d");
    }
}
