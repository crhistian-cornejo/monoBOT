//! Simple T3-Code-style coding subagents (`delegate.*` calls over `app_bridge`
//! from the built-in `monocode_delegate` MCP server).
//!
//! Unlike full `Run`/Swarm orchestration:
//! - Multiple independent delegates can run concurrently (up to `MAX_CONCURRENT`)
//!   without locking the checkout.
//! - `isolation: "shared"` is the default (zero worktree overhead);
//!   `isolation: "worktree"` is opt-in, auto-cleans if unchanged, and supports
//!   one-click Apply/Discard into the parent checkout.
//! - `mode: "async"` is the default (wakes parent once when settled); `mode:
//!   "wait"` blocks up to 45 s and exits early on completion, error, cancel, or
//!   when the child requests user approval/input.
//! - Delegations persist across restarts in SQLite; running tasks from an
//!   abrupt close are marked cancelled and their unchanged worktrees swept.
use super::*;
use crate::conversation::subagent_bar::{
    ApplyDelegatedWorktree, CancelDelegatedAgent, DelegatedChildBanner, DiscardDelegatedWorktree,
    DismissFinishedDelegations, InspectDelegatedAgent, ReturnToDelegationParent,
};
use monocode_core::{
    agent::{AccessMode, Settings},
    app_access as app,
    mono::bridge::Call,
    orchestration::{
        delegate::{self, ChildAgentItem, Delegation, Isolation, Mode, StartRequest, WorkState},
        isolation,
    },
};
use serde_json::{Value, json};

pub(super) struct LiveDelegation {
    pub delegation: Delegation,
    pub checkout: String,
    pub seen_busy: bool,
    pub settling: bool,
    pub waiter: Option<Call>,
    pub _wait_timer: Option<gpui::Task<()>>,
}

#[derive(Default)]
pub(super) struct Delegations {
    pub tasks: HashMap<String, LiveDelegation>,
    pub by_child: HashMap<i64, String>,
    pub by_parent: HashMap<i64, Vec<String>>,
    pub receipts: HashMap<(i64, String), (String, Value)>,
    pub reports: HashMap<i64, Vec<String>>,
    pub next_seq: u64,
}

impl Delegations {
    /// Restore persisted delegations & pending wake-up reports on startup.
    /// Any task that was still non-terminal when the app closed is marked
    /// cancelled, and any unchanged worktrees are returned for background cleanup.
    pub(super) fn restore(
        persisted: HashMap<i64, Vec<Delegation>>,
        reports: HashMap<i64, Vec<String>>,
        session_checkouts: &HashMap<i64, String>,
    ) -> (Self, Vec<(String, isolation::Worker)>, Vec<i64>) {
        let mut state = Self {
            reports,
            ..Default::default()
        };
        let mut cleanup = Vec::new();
        let mut dirty_parents = Vec::new();
        let now = monocode_core::time::now_ms();
        for (parent, list) in persisted {
            let mut parent_dirty = false;
            let checkout = session_checkouts.get(&parent).cloned().unwrap_or_default();
            for mut delegation in list {
                delegation.parent_session = parent;
                if !delegation.state.terminal() {
                    delegation.state = WorkState::Cancelled;
                    delegation.needs_input = false;
                    delegation.finished_at = Some(now);
                    if delegation.error.is_none() {
                        delegation.error = Some("Interrupted when monoBOT closed".into());
                    }
                    delegation.delivered = true;
                    if let Some(worker) = delegation.worktree.clone()
                        && !checkout.is_empty()
                    {
                        cleanup.push((checkout.clone(), worker));
                    }
                    parent_dirty = true;
                }
                let id = delegation.id.clone();
                if let Some(child) = delegation.child_session {
                    state.by_child.insert(child, id.clone());
                }
                state.by_parent.entry(parent).or_default().push(id.clone());
                state.tasks.insert(
                    id,
                    LiveDelegation {
                        delegation,
                        checkout: checkout.clone(),
                        seen_busy: true,
                        settling: false,
                        waiter: None,
                        _wait_timer: None,
                    },
                );
            }
            if parent_dirty {
                dirty_parents.push(parent);
            }
        }
        (state, cleanup, dirty_parents)
    }

    pub(super) fn is_child(&self, session: i64) -> bool {
        self.by_child.contains_key(&session)
    }

    pub(super) fn active_count_for_parent(&self, parent: i64) -> usize {
        self.by_parent
            .get(&parent)
            .map(|ids| {
                ids.iter()
                    .filter(|id| {
                        self.tasks
                            .get(*id)
                            .is_some_and(|live| !live.delegation.state.terminal())
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    pub(super) fn has_child_needing_input(&self, parent: i64) -> bool {
        self.by_parent.get(&parent).is_some_and(|ids| {
            ids.iter().any(|id| {
                self.tasks.get(id).is_some_and(|live| {
                    !live.delegation.state.terminal() && live.delegation.needs_input
                })
            })
        })
    }

    /// Worktree checkout paths currently tracked by active or unapplied
    /// delegations, so `sweep_worktrees` never deletes them.
    pub(super) fn active_worktree_checkouts(&self) -> Vec<String> {
        self.tasks
            .values()
            .filter_map(|live| {
                live.delegation
                    .worktree
                    .as_ref()
                    .map(|w| w.checkout.clone())
            })
            .collect()
    }

    pub(super) fn items_for_parent(&self, parent: i64) -> Vec<ChildAgentItem> {
        let Some(ids) = self.by_parent.get(&parent) else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|id| self.tasks.get(id))
            .map(|live| live.delegation.to_child_item())
            .collect()
    }

    fn snapshot_for_parent(&self, parent: i64) -> Vec<Delegation> {
        let Some(ids) = self.by_parent.get(&parent) else {
            return Vec::new();
        };
        ids.iter()
            .filter_map(|id| self.tasks.get(id).map(|live| live.delegation.clone()))
            .collect()
    }

    fn next_id(&mut self) -> String {
        self.next_seq += 1;
        format!("del-{}-{}", monocode_core::time::now_ms(), self.next_seq)
    }

    fn record_receipt(
        &mut self,
        parent: i64,
        request_id: String,
        fingerprint: String,
        result: Value,
    ) {
        if self.receipts.len() >= 256
            && let Some(key) = self.receipts.keys().next().cloned()
        {
            self.receipts.remove(&key);
        }
        self.receipts
            .insert((parent, request_id), (fingerprint, result));
    }
}

fn reset_child_settings(settings: &mut Settings, parent: i64, access: AccessMode) {
    settings.access = access;
    settings.delegated_by = Some(parent);
    settings.mono = None;
    settings.operator = false;
    settings.operator_enabled = false;
    settings.orchestrator = false;
    settings.delegate_offer = false;
    settings.swarm_offer = false;
    settings.chief_offer = false;
    settings.plan = false;
    settings.environment.clear();
    settings.attachments.clear();
    settings.turns.clear();
    settings.handoff = None;
    settings.new_worktree = false;
    settings.worktree_removed = false;
}

impl Shell {
    pub(super) fn observe_delegation(
        &mut self,
        view: &Entity<Conversation>,
        id: i64,
        cx: &mut Context<Self>,
    ) {
        self.observations.push(cx.subscribe(
            view,
            move |this, _, event: &InspectDelegatedAgent, cx| {
                this.pending_delegation_inspect = Some((id, event.0));
                cx.notify();
            },
        ));
        self.observations.push(cx.subscribe(
            view,
            move |this, _, event: &CancelDelegatedAgent, cx| {
                let _ = this.cancel_delegation_task(&event.0, Some("Cancelled by user"), cx);
            },
        ));
        self.observations.push(cx.subscribe(
            view,
            move |this, _, event: &ApplyDelegatedWorktree, cx| {
                this.apply_delegation_worktree(&event.0, cx);
            },
        ));
        self.observations.push(cx.subscribe(
            view,
            move |this, _, event: &DiscardDelegatedWorktree, cx| {
                this.discard_delegation_worktree(&event.0, cx);
            },
        ));
        self.observations.push(cx.subscribe(
            view,
            move |this, _, _: &DismissFinishedDelegations, cx| {
                this.dismiss_finished_delegations(id, cx);
            },
        ));
        self.observations.push(cx.subscribe(
            view,
            move |this, _, event: &ReturnToDelegationParent, cx| {
                this.pending_delegation_return = Some(event.0);
                cx.notify();
            },
        ));
        let items = self.delegations.items_for_parent(id);
        if !items.is_empty() {
            view.update(cx, |v, cx| v.set_delegated_agents(items, cx));
        }
        if let Some(banner) = self.child_banner_for(id, cx) {
            view.update(cx, |v, cx| v.set_delegated_child_banner(Some(banner), cx));
        }
        // Flush persisted wake-up reports as soon as a parent session is loaded.
        self.deliver_delegation_reports(id, cx);
    }

    fn child_banner_for(&self, child: i64, cx: &App) -> Option<DelegatedChildBanner> {
        let task_id = self.delegations.by_child.get(&child)?;
        let live = self.delegations.tasks.get(task_id)?;
        let parent = live.delegation.parent_session;
        let parent_title = self
            .sessions
            .get(&parent)
            .map(|v| v.read(cx).display_title().to_owned())
            .or_else(|| self.session_summaries.get(&parent).map(|s| s.title.clone()))
            .unwrap_or_default();
        Some(DelegatedChildBanner {
            task_id: live.delegation.id.clone(),
            parent_title,
            role: live.delegation.role.label().to_owned(),
            worktree_branch: live
                .delegation
                .worktree
                .as_ref()
                .map(|w| w.branch.clone())
                .filter(|b| !b.is_empty()),
            changed_files: live.delegation.changed_files.len(),
            worktree_applied: live.delegation.worktree_applied,
            terminal: live.delegation.state.terminal(),
        })
    }

    fn sync_child_banner(&mut self, child: i64, cx: &mut Context<Self>) {
        let banner = self.child_banner_for(child, cx);
        if let Some(view) = self.sessions.get(&child) {
            view.update(cx, |v, cx| v.set_delegated_child_banner(banner, cx));
        }
    }

    /// Execute deferred pane-opening actions triggered from the Subagent Bar or
    /// Agents tab during the next render pass that holds `&mut Window`.
    pub(super) fn open_delegation_requested(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((parent, child)) = self.pending_delegation_inspect.take()
            && self.ensure_session(child, cx).is_some()
        {
            self.open_beside(child, parent, window, cx);
        }
        if let Some(parent) = self.pending_delegation_return.take()
            && self.ensure_session(parent, cx).is_some()
        {
            self.open(parent, window, cx);
        }
    }

    pub(super) fn is_delegated_child(&self, id: i64) -> bool {
        self.delegations.is_child(id)
    }

    pub(super) fn has_delegated_child_needing_input(&self, parent: i64) -> bool {
        self.delegations.has_child_needing_input(parent)
    }

    pub(super) fn delegated_items_for_parent(&self, parent: i64) -> Vec<ChildAgentItem> {
        self.delegations.items_for_parent(parent)
    }

    /// Entry point for `delegate.*` calls arriving on `app_bridge` from the
    /// `monocode_delegate` MCP server (or CLI fallback).
    pub(super) fn handle_delegate_call(&mut self, call: Call, cx: &mut Context<Self>) {
        let action = call
            .action
            .strip_prefix("delegate.")
            .unwrap_or_default()
            .to_owned();
        match action.as_str() {
            "capabilities" => self.delegate_capabilities(call, cx),
            "start" => self.delegate_start(call, cx),
            "status" => self.delegate_status(call, cx),
            "cancel" => self.delegate_cancel(call, cx),
            _ => {
                let _ = call
                    .reply
                    .send(Err(format!("Unknown delegation action \"{action}\"")));
            }
        }
    }

    fn delegate_refusal(&self, session: i64, cx: &App) -> Option<&'static str> {
        if !cx
            .try_global::<crate::settings::Preferences>()
            .is_some_and(|p| p.delegate_offer)
        {
            return Some(
                "Simple coding subagents are turned off in Settings > Chat. Do the work in this chat.",
            );
        }
        if self.delegations.is_child(session) {
            return Some(
                "As a delegated subagent, do the work yourself without spawning further subagents.",
            );
        }
        let Some(view) = self.sessions.get(&session) else {
            return Some("Delegation is not available in this chat.");
        };
        let view = view.read(cx);
        if view.settings.delegated_by.is_some() {
            return Some(
                "As a delegated subagent, do the work yourself without spawning further subagents.",
            );
        }
        if view.is_remote() {
            return Some("Simple coding subagents are not available on remote chats.");
        }
        if view.settings.mono.is_some()
            || view.managed_by().is_some()
            || view.settings.worktree_removed
        {
            return Some("Delegation is not available in this chat.");
        }
        None
    }

    fn delegate_capabilities(&mut self, call: Call, cx: &mut Context<Self>) {
        if let Some(reason) = self.delegate_refusal(call.session, cx) {
            let _ = call.reply.send(Err(reason.into()));
            return;
        }
        let search = call
            .input
            .get("search")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let caller = self.sessions[&call.session].read(cx);
        let project = caller.summary.cwd.clone();
        let provider = caller.summary.provider.clone();
        let account = caller.settings.account.clone();
        let profiles: Vec<_> = Kind::ALL
            .into_iter()
            .map(|kind| {
                let profile = if kind.id() == provider {
                    account.clone()
                } else {
                    crate::accounts::get(cx)
                        .map(|center| center.read(cx).selected(kind, &project))
                        .unwrap_or_default()
                };
                (kind, profile)
            })
            .collect();
        let work = cx
            .background_executor()
            .spawn(async move { delegate::capabilities_catalog(profiles, search.as_deref()) });
        cx.spawn(async move |_, _| {
            let result = work.await;
            let _ = call.reply.send(result);
        })
        .detach();
    }

    fn delegate_start(&mut self, call: Call, cx: &mut Context<Self>) {
        if let Some(reason) = self.delegate_refusal(call.session, cx) {
            let _ = call.reply.send(Err(reason.into()));
            return;
        }
        let req = match delegate::parse_start_request(&call.input) {
            Ok(req) => req,
            Err(error) => {
                let _ = call.reply.send(Err(error));
                return;
            }
        };
        let parent = call.session;
        let idempotency_key = req
            .client_request_id
            .clone()
            .unwrap_or_else(|| call.request_id.clone());
        let fingerprint = app::fingerprint("delegate.start", &call.input);
        if let Some((saved_fp, saved_result)) = self
            .delegations
            .receipts
            .get(&(parent, idempotency_key.clone()))
        {
            let reply = if *saved_fp == fingerprint {
                Ok(saved_result.clone())
            } else {
                Err("clientRequestId was already used with different input".into())
            };
            let _ = call.reply.send(reply);
            return;
        }

        if self.delegations.active_count_for_parent(parent) >= delegate::MAX_CONCURRENT {
            let _ = call.reply.send(Err(format!(
                "At most {} concurrent delegated subagents may run per chat. Wait for one to finish or cancel one with task_cancel.",
                delegate::MAX_CONCURRENT
            )));
            return;
        }

        let caller_view = self.sessions[&parent].read(cx);
        let project = caller_view.summary.cwd.clone();
        let checkout = caller_view
            .settings
            .worktree_cwd
            .clone()
            .unwrap_or_else(|| project.clone());
        let (parent_provider, parent_model) = caller_view.delegation_target(cx);
        let parent_provider = parent_provider.to_owned();
        let parent_model = parent_model.map(str::to_owned);
        let target_provider = req
            .target
            .provider
            .clone()
            .unwrap_or_else(|| parent_provider.clone());
        let Some(target_kind) = Kind::parse(&target_provider) else {
            let _ = call.reply.send(Err(format!(
                "Unknown provider \"{target_provider}\". Call orchestrator_capabilities for available providers."
            )));
            return;
        };
        if !cfg!(test) && monocode_core::provider::resolve(target_kind).is_none() {
            let _ = call.reply.send(Err(format!(
                "Provider \"{}\" is not installed or unavailable on this machine.",
                target_kind.id()
            )));
            return;
        }

        let mut base_settings = caller_view.settings.clone();
        if target_kind.id() != parent_provider {
            base_settings.account = crate::accounts::get(cx)
                .map(|center| center.read(cx).selected(target_kind, &project))
                .unwrap_or_default();
        }
        let requested_model = req.target.model.clone().or_else(|| {
            (target_kind.id() == parent_provider)
                .then_some(parent_model)
                .flatten()
        });
        let parent_access = caller_view.settings.access;
        let requested_access = req
            .runtime_mode
            .as_deref()
            .map(AccessMode::from_id)
            .map(|mode| mode.at_most(parent_access))
            .unwrap_or(parent_access);

        let task_id = self.delegations.next_id();
        let store = self.store.clone();
        let checkout_for_bg = checkout.clone();
        let project_for_bg = project.clone();
        let req_clone = req.clone();
        let task_id_bg = task_id.clone();
        let title_for_session = format!("Subagent · {}", req.title);

        let work = cx.background_executor().spawn(async move {
            // Cache-first model lookup: 0ms latency when cached; only probe
            // live if the cache is empty or lacks an explicitly requested model.
            let models = if cfg!(test) {
                Vec::new()
            } else {
                let cached =
                    monocode_core::catalog::cached_models_for(target_kind, &base_settings.account)
                        .unwrap_or_default();
                let cache_hit = !cached.is_empty()
                    && req_clone
                        .target
                        .model
                        .as_deref()
                        .is_none_or(|m| cached.iter().any(|entry| entry.id == m));
                if cache_hit {
                    cached
                } else if req_clone.target.model.is_some() || !req_clone.target.options.is_empty() {
                    monocode_core::catalog::models_for(target_kind, &base_settings.account)?
                } else {
                    cached
                }
            };

            let mut launch_input = json!({
                "prompt": req_clone.task,
                "harness": target_kind.id(),
                "runtimeMode": requested_access.id(),
            });
            if let Some(model) = &requested_model
                && (req_clone.target.model.is_some() || models.iter().any(|m| m.id == *model))
            {
                launch_input["model"] = json!(model);
            }
            if !req_clone.target.options.is_empty() {
                launch_input["modelSettings"] = json!(req_clone.target.options);
            }
            let mut settings = if cfg!(test) && models.is_empty() {
                let mut s = base_settings;
                s.model = requested_model;
                s.effort = req_clone.target.options.get("effort").cloned();
                s
            } else {
                app::launch_settings(
                    &launch_input,
                    &parent_provider,
                    base_settings,
                    target_kind,
                    &models,
                )?
            };
            reset_child_settings(&mut settings, parent, requested_access);

            let worktree = match req_clone.isolation {
                Isolation::Shared => {
                    settings.worktree_cwd = (monocode_core::files::path_key(&checkout_for_bg)
                        != monocode_core::files::path_key(&project_for_bg))
                    .then_some(checkout_for_bg.clone());
                    None
                }
                Isolation::Worktree => {
                    let path = std::path::Path::new(&checkout_for_bg);
                    if !isolation::available(path) {
                        return Err(
                            "isolation: \"worktree\" requires a local Git checkout with at least one commit. Use isolation: \"shared\" instead."
                                .into(),
                        );
                    }
                    let wt = isolation::create(path, &task_id_bg)?;
                    settings.worktree_cwd = Some(wt.checkout.clone());
                    Some(wt)
                }
            };

            let summary = {
                let store = locked(&store)?;
                let mut summary = store.create(target_kind.id(), &project_for_bg)?;
                summary.title = title_for_session;
                store.title(summary.id, &summary.title)?;
                store.save_agent_settings(summary.id, &settings)?;
                store.set_sidebar_hidden(summary.id, true)?;
                summary
            };
            Ok::<_, String>((summary, settings, worktree))
        });

        cx.spawn(async move |this, cx| {
            let prepared = work.await;
            let _ = this.update(cx, |this, cx| match prepared {
                Ok((summary, settings, worktree)) => {
                    this.finish_delegate_start(
                        parent,
                        task_id,
                        idempotency_key,
                        fingerprint,
                        req,
                        checkout,
                        summary,
                        settings,
                        worktree,
                        call,
                        cx,
                    );
                }
                Err(error) => {
                    let _ = call.reply.send(Err(error));
                }
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_delegate_start(
        &mut self,
        parent: i64,
        task_id: String,
        idempotency_key: String,
        fingerprint: String,
        req: StartRequest,
        checkout: String,
        summary: Session,
        settings: Settings,
        worktree: Option<isolation::Worker>,
        call: Call,
        cx: &mut Context<Self>,
    ) {
        // Parent may have been deleted or had delegation disabled while work ran.
        if let Some(reason) = self.delegate_refusal(parent, cx) {
            let child_id = summary.id;
            let store = self.store.clone();
            cx.background_executor()
                .spawn(async move {
                    if let Ok(mut store) = locked(&store) {
                        let _ = store.delete(child_id);
                    }
                    if let Some(worker) = worktree {
                        let _ = isolation::remove(std::path::Path::new(&checkout), &worker);
                    }
                })
                .detach();
            let _ = call.reply.send(Err(reason.into()));
            return;
        }

        let child_id = summary.id;
        let model = settings.model.clone();
        let effort = settings.effort.clone();
        let provider = summary.provider.clone();

        self.sidebar_hidden_sessions.insert(child_id);
        self.session_worktrees
            .insert(child_id, settings.worktree_cwd.clone());
        self.add(summary, cx);

        let delegation = Delegation {
            id: task_id.clone(),
            parent_session: parent,
            child_session: Some(child_id),
            title: req.title.clone(),
            task: req.task.clone(),
            role: req.role,
            isolation: req.isolation,
            provider,
            model,
            effort,
            state: WorkState::Working,
            summary: None,
            error: None,
            delivered: false,
            needs_input: false,
            started_at: monocode_core::time::now_ms(),
            finished_at: None,
            worktree,
            changed_files: Vec::new(),
            worktree_applied: false,
        };

        let async_reply = {
            let mut value = delegation.status_json();
            value["next"] = json!("end_turn");
            value
        };
        self.delegations
            .record_receipt(parent, idempotency_key, fingerprint, async_reply.clone());
        self.delegations.by_child.insert(child_id, task_id.clone());
        self.delegations
            .by_parent
            .entry(parent)
            .or_default()
            .push(task_id.clone());

        let (waiter, wait_timer) = match req.mode {
            Mode::Async => {
                let _ = call.reply.send(Ok(async_reply));
                (None, None)
            }
            Mode::Wait => {
                let timeout = std::time::Duration::from_millis(req.timeout_ms);
                let wake_id = task_id.clone();
                let timer = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(timeout).await;
                    let _ = this.update(cx, |this, _| {
                        this.timeout_delegation_waiter(&wake_id);
                    });
                });
                (Some(call), Some(timer))
            }
        };

        self.delegations.tasks.insert(
            task_id.clone(),
            LiveDelegation {
                delegation,
                checkout,
                seen_busy: false,
                settling: false,
                waiter,
                _wait_timer: wait_timer,
            },
        );

        let prompt = (!cfg!(test)).then(|| delegate::child_prompt(&req));
        if let Some(view) = self.sessions.get(&child_id) {
            view.update(cx, |v, cx| {
                v.set_delegated_by(Some(parent), cx);
                v.install_transfer(settings, prompt, cx);
            });
        }
        let (busy, immediate_error) = self
            .sessions
            .get(&child_id)
            .map(|v| {
                let r = v.read(cx);
                (
                    r.busy || r.external_submission_pending(),
                    r.delegation_immediate_failure().map(str::to_owned),
                )
            })
            .unwrap_or((false, None));
        if let Some(live) = self.delegations.tasks.get_mut(&task_id) {
            live.seen_busy = busy;
        }
        self.sync_child_banner(child_id, cx);
        self.save_delegations(parent, cx);
        self.sync_delegation_bar(parent, cx);
        if let Some(err) = immediate_error {
            self.settle_delegation(&task_id, false, err, Vec::new(), cx);
        }
        self.invalidate_chrome(cx);
        cx.notify();
    }

    fn timeout_delegation_waiter(&mut self, task_id: &str) {
        let Some(live) = self.delegations.tasks.get_mut(task_id) else {
            return;
        };
        let Some(call) = live.waiter.take() else {
            return;
        };
        live._wait_timer = None;
        let mut value = live.delegation.status_json();
        value["timedOut"] = json!(true);
        value["next"] = json!("end_turn");
        let _ = call.reply.send(Ok(value));
    }

    fn delegate_status(&mut self, call: Call, cx: &mut Context<Self>) {
        let task_id = match delegate::parse_optional_task_id(&call.input) {
            Ok(id) => id,
            Err(error) => {
                let _ = call.reply.send(Err(error));
                return;
            }
        };
        // Omitting taskId lists all delegated tasks for this thread.
        let Some(task_id) = task_id else {
            let tasks: Vec<Value> = self
                .delegations
                .by_parent
                .get(&call.session)
                .into_iter()
                .flatten()
                .filter_map(|id| self.delegations.tasks.get(id))
                .map(|live| live.delegation.status_json())
                .collect();
            let _ = call.reply.send(Ok(json!({"tasks": tasks})));
            return;
        };
        let Some(live) = self.delegations.tasks.get_mut(&task_id) else {
            let _ = call
                .reply
                .send(Err(format!("Delegated task \"{task_id}\" was not found.")));
            return;
        };
        if live.delegation.parent_session != call.session {
            let _ = call
                .reply
                .send(Err("Delegated task belongs to another session.".into()));
            return;
        }
        let mut changed = false;
        if live.delegation.state.terminal() && !live.delegation.delivered {
            live.delegation.delivered = true;
            changed = true;
        }
        let value = live.delegation.status_json();
        if changed {
            self.save_delegations(call.session, cx);
        }
        let _ = call.reply.send(Ok(value));
    }

    fn delegate_cancel(&mut self, call: Call, cx: &mut Context<Self>) {
        let task_id = match delegate::parse_task_id(&call.input, "task_cancel") {
            Ok(id) => id,
            Err(error) => {
                let _ = call.reply.send(Err(error));
                return;
            }
        };
        let owned = self
            .delegations
            .tasks
            .get(&task_id)
            .is_some_and(|live| live.delegation.parent_session == call.session);
        if !owned {
            let _ = call
                .reply
                .send(Err(format!("Delegated task \"{task_id}\" was not found.")));
            return;
        }
        let reason = call.input.get("reason").and_then(Value::as_str);
        let result = self.cancel_delegation_task(&task_id, reason, cx);
        let _ = call.reply.send(result);
    }

    pub(super) fn cancel_delegation_task(
        &mut self,
        task_id: &str,
        reason: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let Some(live) = self.delegations.tasks.get_mut(task_id) else {
            return Err(format!("Delegated task \"{task_id}\" was not found."));
        };
        let parent = live.delegation.parent_session;
        let child = live.delegation.child_session;
        let was_terminal = live.delegation.state.terminal();
        let had_needs_input = live.delegation.needs_input;
        let cleanup = if !was_terminal {
            live.delegation.state = WorkState::Cancelled;
            live.delegation.needs_input = false;
            live.delegation.finished_at = Some(monocode_core::time::now_ms());
            if let Some(reason) = reason.map(str::trim).filter(|s| !s.is_empty()) {
                live.delegation.error = Some(reason.to_owned());
            }
            live.delegation.delivered = true;
            if let Some(waiter) = live.waiter.take() {
                let _ = waiter.reply.send(Ok(live.delegation.status_json()));
            }
            live._wait_timer = None;
            live.delegation
                .worktree
                .clone()
                .map(|wt| (live.checkout.clone(), wt))
        } else {
            None
        };
        let response = live.delegation.status_json();

        if !was_terminal {
            if let Some(child_id) = child {
                self.unseen_finished.remove(&child_id);
                if let Some(view) = self.sessions.get(&child_id) {
                    view.update(cx, |v, cx| v.stop_if_busy(cx));
                }
                self.sync_child_banner(child_id, cx);
                // Cancel any nested delegations if a child had ever spawned them.
                let nested: Vec<String> = self
                    .delegations
                    .by_parent
                    .get(&child_id)
                    .cloned()
                    .unwrap_or_default();
                for sub_id in nested {
                    let _ = self.cancel_delegation_task(&sub_id, reason, cx);
                }
            }
            if let Some((checkout, worker)) = cleanup {
                let task_key = task_id.to_owned();
                let removed = cx.background_executor().spawn(async move {
                    isolation::remove_unreviewed_if_unchanged(
                        std::path::Path::new(&checkout),
                        &worker,
                    )
                });
                cx.spawn(async move |this, cx| {
                    if removed.await {
                        let _ = this.update(cx, |this, cx| {
                            if let Some(live) = this.delegations.tasks.get_mut(&task_key) {
                                live.delegation.worktree = None;
                                let p = live.delegation.parent_session;
                                let c = live.delegation.child_session;
                                this.save_delegations(p, cx);
                                this.sync_delegation_bar(p, cx);
                                if let Some(c) = c {
                                    this.sync_child_banner(c, cx);
                                }
                            }
                        });
                    }
                })
                .detach();
            }
            self.save_delegations(parent, cx);
            self.sync_delegation_bar(parent, cx);
            if had_needs_input {
                self.refresh_session_mark(parent, cx);
            }
            cx.notify();
        }
        Ok(response)
    }

    /// Apply a finished worktree subagent's diff back into the parent checkout
    /// and clean up the temporary worktree & branch on success.
    pub(super) fn apply_delegation_worktree(&mut self, task_id: &str, cx: &mut Context<Self>) {
        let Some(live) = self.delegations.tasks.get(task_id) else {
            return;
        };
        if !live.delegation.state.terminal() || live.delegation.worktree_applied {
            return;
        }
        let Some(worker) = live.delegation.worktree.clone() else {
            return;
        };
        let checkout = live.checkout.clone();
        let parent = live.delegation.parent_session;
        let child = live.delegation.child_session;
        let task_key = task_id.to_owned();
        let work = cx.background_executor().spawn(async move {
            let lead = std::path::Path::new(&checkout);
            let files = isolation::integrate(&worker, lead, &[".".to_owned()])?;
            let _ = isolation::remove(lead, &worker);
            Ok::<_, String>(files)
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(live) = this.delegations.tasks.get_mut(&task_key) else {
                    return;
                };
                match result {
                    Ok(files) => {
                        live.delegation.worktree_applied = true;
                        live.delegation.worktree = None;
                        if !files.is_empty() {
                            live.delegation.changed_files = files;
                        }
                        if let Some(view) = this.sessions.get(&parent) {
                            view.update(cx, |v, cx| v.refresh_git_after_delegation(cx));
                        }
                    }
                    Err(error) => {
                        live.delegation.error = Some(error);
                    }
                }
                this.save_delegations(parent, cx);
                this.sync_delegation_bar(parent, cx);
                if let Some(child_id) = child {
                    this.sync_child_banner(child_id, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Remove a finished worktree subagent's temporary checkout & branch
    /// without applying its changes.
    pub(super) fn discard_delegation_worktree(&mut self, task_id: &str, cx: &mut Context<Self>) {
        let Some(live) = self.delegations.tasks.get_mut(task_id) else {
            return;
        };
        let Some(worker) = live.delegation.worktree.take() else {
            return;
        };
        let checkout = live.checkout.clone();
        let parent = live.delegation.parent_session;
        let child = live.delegation.child_session;
        live.delegation.changed_files.clear();
        cx.background_executor()
            .spawn(async move {
                let _ = isolation::remove(std::path::Path::new(&checkout), &worker);
            })
            .detach();
        self.save_delegations(parent, cx);
        self.sync_delegation_bar(parent, cx);
        if let Some(child_id) = child {
            self.sync_child_banner(child_id, cx);
        }
        cx.notify();
    }

    /// Clear finished delegated items (keeping active tasks and any finished
    /// worktrees that still have unapplied changes).
    pub(super) fn dismiss_finished_delegations(&mut self, parent: i64, cx: &mut Context<Self>) {
        let Some(ids) = self.delegations.by_parent.get_mut(&parent) else {
            return;
        };
        let mut removed = Vec::new();
        ids.retain(|id| {
            let keep = self.delegations.tasks.get(id).is_some_and(|live| {
                !live.delegation.state.terminal()
                    || (live.delegation.worktree.is_some()
                        && !live.delegation.changed_files.is_empty()
                        && !live.delegation.worktree_applied)
            });
            if !keep {
                removed.push(id.clone());
            }
            keep
        });
        for id in removed {
            if let Some(live) = self.delegations.tasks.remove(&id)
                && let Some(child) = live.delegation.child_session
            {
                self.delegations.by_child.remove(&child);
            }
        }
        self.save_delegations(parent, cx);
        self.sync_delegation_bar(parent, cx);
        cx.notify();
    }

    /// React to `SessionChanged` for both delegated children and their parents.
    pub(super) fn delegation_session_changed(&mut self, id: i64, cx: &mut Context<Self>) {
        // Parent became idle: flush any waiting completion reports.
        self.deliver_delegation_reports(id, cx);

        let Some(task_id) = self.delegations.by_child.get(&id).cloned() else {
            return;
        };
        let Some(view) = self.sessions.get(&id) else {
            return;
        };
        let view = view.read(cx);
        let busy = view.busy || view.external_submission_pending();
        let needs_input = view.needs_approval();
        let immediate_failure = (!busy)
            .then(|| view.delegation_immediate_failure().map(str::to_owned))
            .flatten();
        let outcome = (!busy).then(|| view.external_outcome(cx));

        let (parent, needs_changed, should_settle, worker_for_settle) = {
            let Some(live) = self.delegations.tasks.get_mut(&task_id) else {
                return;
            };
            if live.delegation.state.terminal() || live.settling {
                return;
            }
            let parent = live.delegation.parent_session;
            let prev_needs = live.delegation.needs_input;
            live.delegation.needs_input = needs_input;

            // If a child asks for user approval/input while parent is in `mode: "wait"`,
            // end the wait immediately so the user can respond directly on the child.
            if needs_input
                && !prev_needs
                && let Some(waiter) = live.waiter.take()
            {
                live._wait_timer = None;
                let mut value = live.delegation.status_json();
                value["next"] = json!("user_input_required");
                let _ = waiter.reply.send(Ok(value));
            }
            let needs_changed = prev_needs != needs_input;

            if busy {
                live.seen_busy = true;
                (parent, needs_changed, None, None)
            } else if !live.seen_busy {
                // Child failed synchronously before transitioning to busy: settle as Failed.
                (
                    parent,
                    needs_changed,
                    immediate_failure.map(|err| (false, err)),
                    None,
                )
            } else {
                let (success, report) = outcome.unwrap_or_default();
                if let Some(worker) = live.delegation.worktree.clone() {
                    live.settling = true;
                    (
                        parent,
                        needs_changed,
                        Some((success, report)),
                        Some((worker, live.checkout.clone())),
                    )
                } else {
                    (parent, needs_changed, Some((success, report)), None)
                }
            }
        };

        if needs_changed {
            self.sync_delegation_bar(parent, cx);
            self.refresh_session_mark(parent, cx);
            cx.notify();
        }

        let Some((success, report)) = should_settle else {
            return;
        };
        if let Some((worker, checkout)) = worker_for_settle {
            let work = cx.background_executor().spawn(async move {
                let changed = isolation::changed(&worker).unwrap_or_default();
                let cleaned = if changed.is_empty() {
                    isolation::remove_unreviewed_if_unchanged(
                        std::path::Path::new(&checkout),
                        &worker,
                    )
                } else {
                    false
                };
                (changed, cleaned)
            });
            cx.spawn(async move |this, cx| {
                let (changed, cleaned) = work.await;
                let _ = this.update(cx, |this, cx| {
                    if cleaned && let Some(live) = this.delegations.tasks.get_mut(&task_id) {
                        live.delegation.worktree = None;
                    }
                    this.settle_delegation(&task_id, success, report, changed, cx);
                });
            })
            .detach();
        } else {
            self.settle_delegation(&task_id, success, report, Vec::new(), cx);
        }
    }

    fn settle_delegation(
        &mut self,
        task_id: &str,
        success: bool,
        report: String,
        changed_files: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(live) = self.delegations.tasks.get_mut(task_id) else {
            return;
        };
        live.settling = false;
        if live.delegation.state.terminal() {
            return;
        }
        let had_needs_input = live.delegation.needs_input;
        let child = live.delegation.child_session;
        live.delegation.needs_input = false;
        live.delegation.finished_at = Some(monocode_core::time::now_ms());
        live.delegation.changed_files = changed_files;
        if success {
            live.delegation.state = WorkState::ResultAvailable;
            live.delegation.summary = Some(delegate::cap_summary(&report));
        } else {
            live.delegation.state = WorkState::Failed;
            let msg = delegate::cap_summary(&report);
            live.delegation.error = Some(if msg.is_empty() {
                "Delegated subagent turn failed.".into()
            } else {
                msg
            });
        }

        let parent = live.delegation.parent_session;
        let wake_report = if let Some(waiter) = live.waiter.take() {
            live._wait_timer = None;
            live.delegation.delivered = true;
            let _ = waiter.reply.send(Ok(live.delegation.status_json()));
            None
        } else if !live.delegation.delivered {
            live.delegation.delivered = true;
            Some(delegate::completion_report(&live.delegation))
        } else {
            None
        };

        if let Some(child_id) = child {
            self.unseen_finished.remove(&child_id);
            self.sync_child_banner(child_id, cx);
        }
        self.save_delegations(parent, cx);
        self.sync_delegation_bar(parent, cx);
        if had_needs_input {
            self.refresh_session_mark(parent, cx);
        }
        if let Some(wake) = wake_report {
            self.queue_delegation_report(parent, wake, cx);
        }
        cx.notify();
    }

    fn queue_delegation_report(&mut self, parent: i64, report: String, cx: &mut Context<Self>) {
        self.delegations
            .reports
            .entry(parent)
            .or_default()
            .push(report);
        self.save_delegation_reports(parent, cx);
        self.deliver_delegation_reports(parent, cx);
    }

    pub(super) fn save_delegations(&self, parent: i64, cx: &mut Context<Self>) {
        let snapshot = self.delegations.snapshot_for_parent(parent);
        let store = self.store.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = locked(&store).and_then(|s| s.save_delegations(parent, &snapshot));
            })
            .detach();
    }

    fn save_delegation_reports(&mut self, parent: i64, cx: &mut Context<Self>) {
        let reports = self
            .delegations
            .reports
            .get(&parent)
            .cloned()
            .unwrap_or_default();
        let store = self.store.clone();
        cx.background_executor()
            .spawn(async move {
                let _ = locked(&store).and_then(|s| s.save_delegation_reports(parent, &reports));
            })
            .detach();
    }

    pub(super) fn deliver_delegation_reports(&mut self, parent: i64, cx: &mut Context<Self>) {
        if !self.delegations.reports.contains_key(&parent) {
            return;
        }
        if self.ensure_session(parent, cx).is_none() {
            self.delegations.reports.remove(&parent);
            self.save_delegation_reports(parent, cx);
            return;
        }
        let Some(view) = self.sessions.get(&parent).cloned() else {
            return;
        };
        if !view.read(cx).ready_for_external(cx) {
            return;
        }
        let Some(reports) = self.delegations.reports.remove(&parent) else {
            return;
        };
        self.save_delegation_reports(parent, cx);
        view.update(cx, |v, cx| {
            v.send_coordinator_report(reports.join("\n\n"), cx);
        });
    }

    pub(super) fn sync_delegation_bar(&mut self, parent: i64, cx: &mut Context<Self>) {
        let items = self.delegations.items_for_parent(parent);
        if let Some(view) = self.sessions.get(&parent) {
            view.update(cx, |v, cx| v.set_delegated_agents(items.clone(), cx));
        }
        if self.workspace.active == Some(parent)
            && let Some(panel) = self.right_panel.clone()
        {
            let agents = panel.read(cx).agents.clone();
            agents.update(cx, |pane, cx| pane.set_delegated(parent, items, cx));
        }
    }

    /// Clean up delegations when either a parent session or a child session is
    /// deleted.
    pub(super) fn forget_delegations_for_session(&mut self, id: i64, cx: &mut Context<Self>) {
        // Case 1: a parent session was deleted.
        if let Some(task_ids) = self.delegations.by_parent.remove(&id) {
            for task_id in task_ids {
                let _ = self.cancel_delegation_task(&task_id, Some("Parent session deleted"), cx);
                if let Some(live) = self.delegations.tasks.remove(&task_id)
                    && let Some(child) = live.delegation.child_session
                {
                    self.delegations.by_child.remove(&child);
                }
            }
            self.save_delegations(id, cx);
        }
        if self.delegations.reports.remove(&id).is_some() {
            self.save_delegation_reports(id, cx);
        }

        // Case 2: a delegated child session was deleted directly.
        if let Some(task_id) = self.delegations.by_child.remove(&id) {
            let parent = self
                .delegations
                .tasks
                .get(&task_id)
                .map(|live| live.delegation.parent_session);
            let _ = self.cancel_delegation_task(&task_id, Some("Subagent session deleted"), cx);
            if let Some(live) = self.delegations.tasks.get_mut(&task_id) {
                live.delegation.child_session = None;
            }
            if let Some(parent) = parent {
                self.save_delegations(parent, cx);
                self.sync_delegation_bar(parent, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    use monocode_core::store::Store;

    fn call(
        shell: &mut Shell,
        session: i64,
        action: &str,
        request_id: &str,
        input: Value,
        cx: &mut Context<Shell>,
    ) -> std::sync::mpsc::Receiver<Result<Value, String>> {
        let (reply, rx) = std::sync::mpsc::channel();
        shell.handle_delegate_call(
            Call {
                session,
                request_id: request_id.into(),
                action: format!("delegate.{action}"),
                input,
                reply,
            },
            cx,
        );
        rx
    }

    struct TempDir(std::path::PathBuf);
    impl TempDir {
        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_shell(cx: &mut TestAppContext) -> (gpui::WindowHandle<Shell>, i64, TempDir) {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = TempDir(std::env::temp_dir().join(format!(
            "monocode-delegation-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        )));
        let _ = std::fs::remove_dir_all(dir.path());
        std::fs::create_dir_all(dir.path()).unwrap();
        let cwd = dir
            .path()
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let store = Store::open(std::path::Path::new(":memory:")).unwrap();
        let summary = store.create("claude", &cwd).unwrap();
        let id = summary.id;
        let mut state = Workspace::default();
        state.add_project(&cwd);
        state.open(id);
        let saved = serde_json::to_string(&state).unwrap();
        let store = Arc::new(Mutex::new(store));
        let window = cx.update(|cx| {
            crate::input::bind(cx);
            cx.set_reduce_motion(true);
            cx.set_global(crate::settings::Preferences::default());
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|cx| {
                    let mut shell = Shell::new(store, vec![summary], cwd.clone(), Some(saved), cx);
                    shell.ensure_session(id, cx);
                    shell
                })
            })
            .unwrap()
        });
        cx.run_until_parked();
        (window, id, dir)
    }

    #[gpui::test]
    fn shared_async_delegation_hides_from_sidebar_updates_bar_and_wakes_parent_once(
        cx: &mut TestAppContext,
    ) {
        let (window, parent, _dir) = test_shell(cx);
        let rx = window
            .update(cx, |shell, _, cx| {
                // Hold parent busy while delegating, as in a real turn.
                shell.sessions[&parent].update(cx, |v, cx| v.test_turn(true, "Working", cx));
                call(
                    shell,
                    parent,
                    "start",
                    "req-1",
                    json!({
                        "task": "Review auth logic",
                        "title": "Review auth",
                        "role": "review",
                        "isolation": "shared",
                        "mode": "async",
                        "target": {"provider": "codex", "model": "gpt-5.4", "effort": "high"},
                        "clientRequestId": "idem-1"
                    }),
                    cx,
                )
            })
            .unwrap();
        cx.run_until_parked();
        let started = rx.try_recv().unwrap().unwrap();
        let task_id = started["taskId"].as_str().unwrap().to_owned();
        let child = started["childSessionId"].as_i64().unwrap();
        assert_eq!(started["workState"], "working");
        assert_eq!(started["isolation"], "shared");
        assert_eq!(started["provider"], "codex");
        assert_eq!(started["model"], "gpt-5.4");
        assert_eq!(started["next"], "end_turn");

        window
            .update(cx, |shell, _, cx| {
                // Child is hidden from the main sidebar, never locked by managed_by,
                // and appears in the parent's Subagent Bar.
                assert!(shell.sidebar_hidden_sessions.contains(&child));
                assert!(shell.is_delegated_child(child));
                assert!(shell.sessions[&child].read(cx).managed_by().is_none());
                assert_eq!(shell.sessions[&child].read(cx).delegated_by(), Some(parent));
                assert_eq!(shell.sessions[&parent].read(cx).delegated_agents.len(), 1);
                assert_eq!(
                    shell.sessions[&parent].read(cx).delegated_agents[0].title,
                    "Review auth"
                );

                // Omitting taskId in task_status lists all tasks for this parent.
                let list_rx = call(shell, parent, "status", "req-list", json!({}), cx);
                let list = list_rx.try_recv().unwrap().unwrap();
                assert_eq!(list["tasks"].as_array().unwrap().len(), 1);
                assert_eq!(list["tasks"][0]["taskId"], task_id);

                // Retrying with the same clientRequestId returns the cached receipt.
                let dup = call(
                    shell,
                    parent,
                    "start",
                    "req-2",
                    json!({
                        "task": "Review auth logic",
                        "title": "Review auth",
                        "role": "review",
                        "isolation": "shared",
                        "mode": "async",
                        "target": {"provider": "codex", "model": "gpt-5.4", "effort": "high"},
                        "clientRequestId": "idem-1"
                    }),
                    cx,
                );
                assert_eq!(dup.try_recv().unwrap().unwrap()["taskId"], task_id);

                // A delegated child cannot spawn further subagents.
                let nested = call(
                    shell,
                    child,
                    "start",
                    "req-nested",
                    json!({"task": "Do something else"}),
                    cx,
                );
                assert!(
                    nested
                        .try_recv()
                        .unwrap()
                        .unwrap_err()
                        .contains("do the work yourself")
                );

                // Simulate child starting its turn.
                shell.sessions[&child].update(cx, |v, cx| v.test_turn(true, "Working", cx));
            })
            .unwrap();
        cx.run_until_parked();

        window
            .update(cx, |shell, _, cx| {
                // Simulate child completing its turn.
                shell.sessions[&child].update(cx, |v, cx| v.test_turn(false, "Ready", cx));
            })
            .unwrap();
        cx.run_until_parked();

        window
            .update(cx, |shell, _, cx| {
                // Finished delegated child must never stick in unseen_finished.
                assert!(!shell.unseen_finished.contains(&child));
                let status_rx = call(
                    shell,
                    parent,
                    "status",
                    "req-status",
                    json!({"taskId": task_id}),
                    cx,
                );
                let status = status_rx.try_recv().unwrap().unwrap();
                assert!(matches!(
                    status["workState"].as_str(),
                    Some("result_available" | "failed")
                ));
                // Report was queued for parent while parent was still busy.
                assert_eq!(
                    shell.delegations.reports.get(&parent).map(Vec::len),
                    Some(1)
                );
            })
            .unwrap();
    }

    #[gpui::test]
    fn cancelling_a_delegation_marks_it_cancelled_and_wakes_waiter(cx: &mut TestAppContext) {
        let (window, parent, _dir) = test_shell(cx);
        let wait_rx = window
            .update(cx, |shell, _, cx| {
                call(
                    shell,
                    parent,
                    "start",
                    "w-1",
                    json!({
                        "task": "Long running task",
                        "title": "Long task",
                        "mode": "wait",
                        "timeoutMs": 30000
                    }),
                    cx,
                )
            })
            .unwrap();
        cx.run_until_parked();
        let task_id = window
            .update(cx, |shell, _, cx| {
                let task_id = shell.delegations.by_parent[&parent][0].clone();
                let cancel_rx = call(
                    shell,
                    parent,
                    "cancel",
                    "c-1",
                    json!({"taskId": task_id, "reason": "No longer needed"}),
                    cx,
                );
                let cancelled = cancel_rx.try_recv().unwrap().unwrap();
                assert_eq!(cancelled["workState"], "cancelled");
                task_id
            })
            .unwrap();
        let waiter_result = wait_rx.try_recv().unwrap().unwrap();
        assert_eq!(waiter_result["taskId"], task_id);
        assert_eq!(waiter_result["workState"], "cancelled");
    }

    #[gpui::test]
    fn enforces_delegate_offer_runtime_mode_clamp_and_concurrency_cap(cx: &mut TestAppContext) {
        let (window, parent, _dir) = test_shell(cx);
        // Refuses when delegate_offer is disabled in Settings > Chat.
        cx.update(|cx| {
            cx.set_global(crate::settings::Preferences {
                delegate_offer: false,
                ..Default::default()
            });
        });
        let refused = window
            .update(cx, |shell, _, cx| {
                call(
                    shell,
                    parent,
                    "start",
                    "off-1",
                    json!({"task": "Do work"}),
                    cx,
                )
            })
            .unwrap();
        assert!(
            refused
                .try_recv()
                .unwrap()
                .unwrap_err()
                .contains("turned off")
        );

        // Re-enable and set parent to ReadOnly: child cannot escalate to full-access.
        cx.update(|cx| cx.set_global(crate::settings::Preferences::default()));
        let clamped_rx = window
            .update(cx, |shell, _, cx| {
                shell.sessions[&parent].update(cx, |v, _| v.settings.access = AccessMode::ReadOnly);
                call(
                    shell,
                    parent,
                    "start",
                    "clamp-1",
                    json!({"task": "Inspect files", "runtimeMode": "full-access"}),
                    cx,
                )
            })
            .unwrap();
        cx.run_until_parked();
        let started = clamped_rx.try_recv().unwrap().unwrap();
        let child = started["childSessionId"].as_i64().unwrap();
        window
            .update(cx, |shell, _, cx| {
                assert_eq!(
                    shell.sessions[&child].read(cx).settings.access,
                    AccessMode::ReadOnly
                );
            })
            .unwrap();

        // Fill remaining concurrent slots up to MAX_CONCURRENT, then verify the next is rejected.
        for i in 1..delegate::MAX_CONCURRENT {
            let rx = window
                .update(cx, |shell, _, cx| {
                    call(
                        shell,
                        parent,
                        "start",
                        &format!("cap-{i}"),
                        json!({"task": format!("Task {i}")}),
                        cx,
                    )
                })
                .unwrap();
            cx.run_until_parked();
            assert!(rx.try_recv().unwrap().is_ok());
        }
        let overflow = window
            .update(cx, |shell, _, cx| {
                call(
                    shell,
                    parent,
                    "start",
                    "cap-overflow",
                    json!({"task": "One too many"}),
                    cx,
                )
            })
            .unwrap();
        assert!(
            overflow
                .try_recv()
                .unwrap()
                .unwrap_err()
                .contains("concurrent")
        );
    }

    #[gpui::test]
    fn restore_cancels_interrupted_tasks_and_preserves_child_tracking(cx: &mut TestAppContext) {
        let mut persisted = HashMap::new();
        persisted.insert(
            10,
            vec![
                Delegation {
                    id: "del-running".into(),
                    parent_session: 10,
                    child_session: Some(11),
                    title: "Interrupted task".into(),
                    state: WorkState::Working,
                    ..Default::default()
                },
                Delegation {
                    id: "del-done".into(),
                    parent_session: 10,
                    child_session: Some(12),
                    title: "Finished task".into(),
                    state: WorkState::ResultAvailable,
                    summary: Some("All good".into()),
                    ..Default::default()
                },
            ],
        );
        let (restored, _cleanup, dirty) =
            Delegations::restore(persisted, HashMap::new(), &HashMap::new());
        assert_eq!(dirty, vec![10]);
        assert!(restored.is_child(11));
        assert!(restored.is_child(12));
        assert_eq!(
            restored.tasks["del-running"].delegation.state,
            WorkState::Cancelled
        );
        assert_eq!(
            restored.tasks["del-done"].delegation.state,
            WorkState::ResultAvailable
        );
        let _ = cx;
    }
}
