//! Unified inline subagent bar above the composer, plus the child-session
//! banner. Combines harness-native subagents (cached on the transcript) with
//! cross-provider/worktree `delegate_task` subagents into one compact strip.
use super::*;
use gpui::{AnyElement, FontWeight, Role, SharedString, div, prelude::*, px};
use monocode_core::orchestration::delegate::{ChildAgentItem, ChildSource, ChildStatus};

/// Click on a delegated subagent pill: open its session beside the parent.
pub(crate) struct InspectDelegatedAgent(pub(crate) i64);
/// Click on a delegated subagent pill's cancel button.
pub(crate) struct CancelDelegatedAgent(pub(crate) String);
/// Apply a finished worktree subagent's diff back into the parent checkout.
pub(crate) struct ApplyDelegatedWorktree(pub(crate) String);
/// Discard a finished worktree subagent's temporary checkout & branch.
pub(crate) struct DiscardDelegatedWorktree(pub(crate) String);
/// Clear finished delegated subagents (without unapplied worktrees) from the bar.
pub(crate) struct DismissFinishedDelegations;
/// Click on a delegated child session's "Back to parent" button.
pub(crate) struct ReturnToDelegationParent(pub(crate) i64);

impl EventEmitter<InspectDelegatedAgent> for Conversation {}
impl EventEmitter<CancelDelegatedAgent> for Conversation {}
impl EventEmitter<ApplyDelegatedWorktree> for Conversation {}
impl EventEmitter<DiscardDelegatedWorktree> for Conversation {}
impl EventEmitter<DismissFinishedDelegations> for Conversation {}
impl EventEmitter<ReturnToDelegationParent> for Conversation {}

/// Display metadata for a delegated child session's top-of-composer banner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DelegatedChildBanner {
    pub task_id: String,
    pub parent_title: String,
    pub role: String,
    pub worktree_branch: Option<String>,
    pub changed_files: usize,
    pub worktree_applied: bool,
    pub terminal: bool,
}

impl Conversation {
    pub(crate) fn set_delegated_agents(
        &mut self,
        agents: Vec<ChildAgentItem>,
        cx: &mut Context<Self>,
    ) {
        if self.delegated_agents != agents {
            self.delegated_agents = agents;
            cx.notify();
        }
    }

    pub(crate) fn set_delegated_child_banner(
        &mut self,
        banner: Option<DelegatedChildBanner>,
        cx: &mut Context<Self>,
    ) {
        if self.delegated_child_banner != banner {
            self.delegated_child_banner = banner;
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn delegated_by(&self) -> Option<i64> {
        self.settings.delegated_by
    }

    pub(crate) fn set_delegated_by(&mut self, parent: Option<i64>, cx: &mut Context<Self>) {
        if self.settings.delegated_by != parent {
            self.settings.delegated_by = parent;
            cx.notify();
        }
    }

    /// Detect when a child turn failed synchronously before transitioning to
    /// `busy` (e.g. untrusted project, auth failure, missing CLI).
    pub(crate) fn delegation_immediate_failure(&self) -> Option<&str> {
        if self.busy || self.loading || self.external_submission_pending() {
            return None;
        }
        let status = self.status.trim();
        if status.is_empty()
            || status == "Ready"
            || status.starts_with("Loading")
            || status.starts_with("Working")
        {
            return None;
        }
        Some(status)
    }

    pub(crate) fn refresh_git_after_delegation(&mut self, cx: &mut Context<Self>) {
        self.refresh_git(cx);
    }

    /// Lightweight banner on a delegated child session so the user knows which
    /// parent spawned it, without locking out direct approvals or questions.
    pub(super) fn delegated_child_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let parent = self.settings.delegated_by?;
        if self.managed_by.is_some() {
            return None;
        }
        let info = self.delegated_child_banner.as_ref();
        let label = match info {
            Some(b) if !b.parent_title.is_empty() => {
                format!("{} subagent of \"{}\"", b.role, b.parent_title)
            }
            Some(b) => format!("{} subagent", b.role),
            None => "Delegated coding subagent · approvals appear here directly".into(),
        };
        let mut bar = div()
            .id("delegated-child-banner")
            .mb_2()
            .px_3()
            .py_1p5()
            .rounded_lg()
            .border_1()
            .border_color(content(0.08))
            .bg(content(0.035))
            .flex()
            .items_center()
            .gap_2()
            .text_size(px(12.))
            .text_color(content(0.65))
            .child(icon("share", 13.).text_color(accent_color().opacity(0.85)))
            .child(div().flex_1().min_w_0().truncate().child(label));

        if let Some(b) = info {
            if let Some(branch) = &b.worktree_branch {
                let wt_text = if b.changed_files > 0 {
                    format!("{branch} · +{} file{}", b.changed_files, if b.changed_files == 1 { "" } else { "s" })
                } else {
                    branch.clone()
                };
                bar = bar.child(
                    div()
                        .flex_shrink_0()
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(content(0.06))
                        .text_size(px(10.5))
                        .text_color(content(0.55))
                        .child(wt_text),
                );
            }
            if b.terminal && b.worktree_branch.is_some() && b.changed_files > 0 && !b.worktree_applied {
                let apply_id = b.task_id.clone();
                let discard_id = b.task_id.clone();
                bar = bar
                    .child(
                        tool_pill("child-apply-worktree", "Apply worktree changes to parent")
                            .child("Apply")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(ApplyDelegatedWorktree(apply_id.clone()));
                            })),
                    )
                    .child(
                        tool_pill("child-discard-worktree", "Discard temporary worktree")
                            .child("Discard")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(DiscardDelegatedWorktree(discard_id.clone()));
                            })),
                    );
            } else if b.worktree_applied {
                bar = bar.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(10.5))
                        .text_color(crate::theme::success())
                        .child("Applied"),
                );
            }
        }

        Some(
            bar.child(
                tool_pill("return-delegation-parent", "Back to parent")
                    .child("Back to parent")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(ReturnToDelegationParent(parent));
                    })),
            )
            .into_any_element(),
        )
    }

    /// Unified horizontal subagent bar combining cached native provider
    /// subagents (Claude `Agent`, Codex `spawn_agent`, etc.) and `delegate_task`
    /// children. Finished pills fold cleanly so long chats never bloat the composer.
    pub(super) fn subagent_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let native = self.transcript.read(cx).native_subagents();
        let total = native.len() + self.delegated_agents.len();
        if total == 0 {
            return None;
        }
        let mut active_items: Vec<ChildAgentItem> = Vec::new();
        let mut finished_items: Vec<ChildAgentItem> = Vec::new();
        let mut has_unapplied_worktree = false;
        let mut has_dismissable_delegated = false;

        for item in native.iter().chain(self.delegated_agents.iter()) {
            let unapplied_wt = matches!(
                &item.source,
                ChildSource::Delegated {
                    worktree_branch: Some(_),
                    changed_files,
                    worktree_applied: false,
                    ..
                } if !changed_files.is_empty()
            );
            if item.status.active() || unapplied_wt {
                if unapplied_wt {
                    has_unapplied_worktree = true;
                }
                active_items.push(item.clone());
            } else {
                if matches!(item.source, ChildSource::Delegated { .. }) {
                    has_dismissable_delegated = true;
                }
                finished_items.push(item.clone());
            }
        }
        drop(native);

        let running = active_items
            .iter()
            .filter(|i| i.status == ChildStatus::Working)
            .count();
        let needs_input = active_items
            .iter()
            .filter(|i| i.status == ChildStatus::NeedsInput)
            .count();
        let finished_count = finished_items.len();

        // Keep active & unapplied worktree items always visible; fold finished
        // items once there are active ones or more than 3 finished pills.
        let show_finished = self.subagents_show_finished
            || (active_items.is_empty() && finished_count <= 3);

        let reduce_motion = cx.reduce_motion();
        let summary = if needs_input > 0 {
            format!(
                "{total} subagent{} · {needs_input} needs you",
                if total == 1 { "" } else { "s" },
            )
        } else if running > 0 {
            format!(
                "{total} subagent{} · {running} running",
                if total == 1 { "" } else { "s" },
            )
        } else if has_unapplied_worktree {
            format!(
                "{total} subagent{} · changes ready",
                if total == 1 { "" } else { "s" },
            )
        } else {
            format!(
                "{total} subagent{} finished",
                if total == 1 { "" } else { "s" },
            )
        };

        let mut header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if needs_input > 0 {
                        tint(AMBER_400, 0.9)
                    } else {
                        content(0.55)
                    })
                    .child(icon("users", 12.).text_color(if needs_input > 0 {
                        tint(AMBER_400, 0.9)
                    } else {
                        content(0.45)
                    }))
                    .child(summary.clone()),
            );

        let mut actions = div().flex().items_center().gap_1p5();
        let can_toggle = finished_count > 0 && (!active_items.is_empty() || finished_count > 3);
        if can_toggle {
            let toggle_label = if show_finished {
                "Hide finished".to_owned()
            } else {
                format!("Show {finished_count} finished")
            };
            actions = actions.child(
                div()
                    .id("subagent-toggle-finished")
                    .role(Role::Button)
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .text_size(px(10.5))
                    .text_color(content(0.5))
                    .hover(|s| s.bg(content(0.08)).text_color(content(0.85)))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.subagents_show_finished = !this.subagents_show_finished;
                        cx.notify();
                    }))
                    .child(toggle_label),
            );
        }
        if has_dismissable_delegated {
            actions = actions.child(
                div()
                    .id("subagent-clear-finished")
                    .role(Role::Button)
                    .aria_label("Clear finished delegated subagents")
                    .px_1p5()
                    .py_0p5()
                    .rounded_sm()
                    .text_size(px(10.5))
                    .text_color(content(0.45))
                    .hover(|s| s.bg(content(0.08)).text_color(content(0.85)))
                    .cursor_pointer()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.emit(DismissFinishedDelegations);
                    }))
                    .child("Clear"),
            );
        }
        header = header.child(actions);

        let mut visible: Vec<ChildAgentItem> = active_items;
        if show_finished {
            visible.extend(finished_items);
        }

        let mut container = div()
            .id("subagent-bar")
            .debug_selector(|| "subagent-bar".into())
            .role(Role::Group)
            .aria_label(SharedString::from(summary))
            .mb_2()
            .px_2p5()
            .py_1p5()
            .rounded_lg()
            .border_1()
            .border_color(if needs_input > 0 {
                tint(AMBER_400, 0.35)
            } else {
                content(0.08)
            })
            .bg(content(0.03))
            .flex()
            .flex_col()
            .gap_1p5()
            .child(header);

        if !visible.is_empty() {
            container = container.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1p5()
                    .children(
                        visible
                            .into_iter()
                            .enumerate()
                            .map(|(ix, item)| self.subagent_pill(ix, item, reduce_motion, cx)),
                    ),
            );
        }

        Some(container.into_any_element())
    }

    fn subagent_pill(
        &self,
        ix: usize,
        item: ChildAgentItem,
        reduce_motion: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let spinner_id = SharedString::from(format!("subagent-pill-spin-{ix}-{}", item.id));
        let mark: AnyElement = match item.status {
            ChildStatus::Working if reduce_motion => {
                crate::session_mark::spinner_at(0.3).into_any_element()
            }
            ChildStatus::Working => crate::session_mark::spinner(spinner_id).into_any_element(),
            ChildStatus::NeedsInput => icon("circle-alert", 13.)
                .text_color(tint(AMBER_400, 0.95))
                .into_any_element(),
            ChildStatus::Done => crate::session_mark::done_check(13.).into_any_element(),
            ChildStatus::Failed => icon("circle-x", 13.)
                .text_color(crate::theme::danger())
                .into_any_element(),
            ChildStatus::Cancelled => icon("circle-dashed-hi", 13.)
                .text_color(content(0.35))
                .into_any_element(),
        };
        let provider_label = Kind::from_id(&item.provider).label();
        let meta = match item.model.as_deref() {
            Some(model) if !model.is_empty() => {
                format!(
                    "{provider_label} · {}",
                    model_name(Kind::from_id(&item.provider), Some(model))
                )
            }
            _ => provider_label.to_owned(),
        };
        let (worktree_badge, apply_task_id, cancel_task) = match &item.source {
            ChildSource::Delegated {
                task_id,
                worktree_branch,
                changed_files,
                worktree_applied,
                ..
            } => {
                let wt = if worktree_branch.is_some() {
                    if !changed_files.is_empty() {
                        Some(format!("wt · +{}", changed_files.len()))
                    } else {
                        Some("wt".to_owned())
                    }
                } else if *worktree_applied {
                    Some("applied".to_owned())
                } else {
                    None
                };
                let apply = (!item.status.active()
                    && worktree_branch.is_some()
                    && !changed_files.is_empty()
                    && !worktree_applied)
                    .then(|| task_id.clone());
                let cancel = item.status.active().then(|| task_id.clone());
                (wt, apply, cancel)
            }
            ChildSource::Native { .. } => (None, None, None),
        };
        let aria = if item.detail.is_empty() {
            format!("{} ({}, {})", item.title, meta, item.status.label())
        } else {
            format!(
                "{} ({}, {}): {}",
                item.title,
                meta,
                item.status.label(),
                item.detail
            )
        };
        let click_source = item.source.clone();
        let mut pill = div()
            .id(SharedString::from(format!("subagent-pill-{ix}")))
            .debug_selector(move || format!("subagent-pill-{ix}"))
            .role(Role::Button)
            .aria_label(SharedString::from(aria))
            .max_w(px(360.))
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(if item.status == ChildStatus::NeedsInput {
                tint(AMBER_400, 0.45)
            } else {
                content(0.09)
            })
            .bg(if item.status == ChildStatus::NeedsInput {
                tint(AMBER_400, 0.08)
            } else {
                content(0.04)
            })
            .hover(|s| s.bg(content(0.08)).border_color(content(0.16)))
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_1p5()
            .text_size(px(11.5))
            .on_click(cx.listener(move |this, _, _, cx| match &click_source {
                ChildSource::Delegated {
                    session_id: Some(session_id),
                    ..
                } => cx.emit(InspectDelegatedAgent(*session_id)),
                ChildSource::Native { tool_id } => {
                    let tool_id = tool_id.clone();
                    this.transcript
                        .update(cx, |t, cx| t.reveal_native_subagent(&tool_id, cx));
                }
                _ => {}
            }))
            .child(
                div()
                    .size(px(14.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(mark),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(content(0.88))
                    .child(item.title),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(10.5))
                    .text_color(content(0.45))
                    .child(meta),
            );
        if let Some(badge) = worktree_badge {
            pill = pill.child(
                div()
                    .flex_shrink_0()
                    .px_1()
                    .rounded_sm()
                    .bg(content(0.06))
                    .text_size(px(10.))
                    .text_color(if badge == "applied" {
                        crate::theme::success()
                    } else {
                        content(0.55)
                    })
                    .child(badge),
            );
        }
        if let Some(task_id) = apply_task_id {
            let discard_id = task_id.clone();
            pill = pill
                .child(
                    div()
                        .id(SharedString::from(format!("subagent-apply-{ix}")))
                        .role(Role::Button)
                        .aria_label("Apply worktree changes")
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .bg(accent_color().opacity(0.16))
                        .text_size(px(10.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(accent_color())
                        .hover(|s| s.bg(accent_color().opacity(0.28)))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(ApplyDelegatedWorktree(task_id.clone()));
                        }))
                        .child("Apply"),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("subagent-discard-{ix}")))
                        .role(Role::Button)
                        .aria_label("Discard worktree")
                        .size(px(16.))
                        .flex_shrink_0()
                        .rounded_sm()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(content(0.4))
                        .hover(|s| s.bg(content(0.12)).text_color(crate::theme::danger()))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(DiscardDelegatedWorktree(discard_id.clone()));
                        }))
                        .child(icon("close", 10.)),
                );
        }
        if let Some(task_id) = cancel_task {
            pill = pill.child(
                div()
                    .id(SharedString::from(format!("subagent-cancel-{ix}")))
                    .role(Role::Button)
                    .aria_label("Cancel subagent")
                    .size(px(16.))
                    .flex_shrink_0()
                    .rounded_sm()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(content(0.4))
                    .hover(|s| s.bg(content(0.12)).text_color(content(0.9)))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(CancelDelegatedAgent(task_id.clone()));
                    }))
                    .child(icon("close", 10.)),
            );
        }
        pill.into_any_element()
    }
}
