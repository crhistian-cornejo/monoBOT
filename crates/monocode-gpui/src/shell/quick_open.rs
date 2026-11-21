use super::*;
use crate::pickers::{ProjectMeta, ProjectPicked, ProjectPicker};
use crate::quick_open::{Command, Picked, QuickOpen};
pub(super) struct Open {
    picker: Entity<QuickOpen>,
    restore: Option<FocusHandle>,
    _events: Subscription,
}
pub(super) struct ProjectSwitcher {
    picker: Entity<ProjectPicker>,
    restore: Option<FocusHandle>,
    _events: Subscription,
}
impl Shell {
    pub(super) fn project_picker_meta(&self, cx: &App) -> HashMap<String, ProjectMeta> {
        let mut meta: HashMap<String, ProjectMeta> = self
            .workspace
            .projects
            .iter()
            .map(|path| {
                let branch = (!path.starts_with("remote://"))
                    .then(|| crate::git_cache::get(path).and_then(|s| s.current))
                    .flatten();
                (
                    path.clone(),
                    ProjectMeta {
                        branch,
                        attention: 0,
                        working: 0,
                    },
                )
            })
            .collect();
        for &id in &self.order {
            let info = self.session_metadata(id, cx);
            if info.summary.archived {
                continue;
            }
            if let Some(entry) = meta.get_mut(&info.summary.cwd) {
                if info.needs_approval() {
                    entry.attention += 1;
                } else if info.busy || self.busy_sessions.contains(&id) {
                    entry.working += 1;
                }
            }
        }
        meta
    }
    pub(super) fn close_project_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.project_switcher.take() {
            if let Some(restore) = open.restore {
                window.focus(&restore, cx);
            } else {
                self.focus_active(window, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn open_project_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.project_switcher.is_some() {
            self.close_project_switcher(window, cx);
            return;
        }
        let restore = window.focused(cx);
        self.close_menu(cx);
        self.close_preview(cx);
        if self.quick_open.is_some() {
            self.close_quick_open(window, cx);
        }
        let projects = self.workspace.projects_by_mru();
        let meta = self.project_picker_meta(cx);
        let (monos, active_mono) = self
            .monos
            .as_ref()
            .filter(|_| self.workspace.preferences.monos)
            .map(|manager| {
                let manager = manager.read(cx);
                let monos = manager
                    .roster
                    .monos
                    .iter()
                    .filter(|mono| !mono.is_personal())
                    .map(|mono| crate::pickers::PickerMono {
                        id: mono.id.clone(),
                        name: mono.label(),
                        mascot: mono.mascot.clone(),
                        color: mono.color,
                    })
                    .collect();
                (monos, manager.active.clone())
            })
            .unwrap_or_default();
        let picker = cx.new(|cx| {
            ProjectPicker::new(&projects, &self.workspace.project, cx)
                .appearance(self.workspace.project_appearance.clone())
                .meta(meta)
                .allow_remote()
                .wide()
                .monos(monos, active_mono, cx)
                .preselect_previous()
        });
        let events = cx.subscribe_in(
            &picker,
            window,
            |this, _, picked: &ProjectPicked, window, cx| {
                this.close_project_switcher(window, cx);
                match picked {
                    ProjectPicked::Project(path) => {
                        this.select_project(path.clone(), window, cx);
                    }
                    ProjectPicked::Mono(id) => {
                        if let Some(monos) = this.monos.clone() {
                            monos.update(cx, |m, cx| m.open(id, window, cx));
                        }
                    }
                    ProjectPicked::New => this.open_project(cx),
                    ProjectPicked::Remote => {
                        this.open_remote_project(window, cx);
                        return;
                    }
                }
                this.focus_active(window, cx);
                this.invalidate_chrome(cx);
                cx.notify();
            },
        );
        let focus = picker.read(cx).search_focus(cx);
        window.focus(&focus, cx);
        self.project_switcher = Some(ProjectSwitcher {
            picker,
            restore,
            _events: events,
        });
        cx.notify();
    }
    pub(super) fn project_switcher_modal(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.project_switcher.as_ref()?;
        let viewport = window.viewport_size();
        let width = 520f32.min(viewport.width.as_f32() - 32.);
        let height = open
            .picker
            .read(cx)
            .fitted_height(0., cx)
            .min(viewport.height.as_f32() * 0.72);
        let anchor = Anchor::Point(gpui::point(
            px((viewport.width.as_f32() - width) / 2.),
            px((viewport.height.as_f32() * 0.16).max(32.)),
        ));
        let weak = cx.weak_entity();
        Some(
            div()
                .absolute()
                .size_full()
                .child(crate::modal::scrim("project-switcher-scrim"))
                .child(
                    popover("project-switcher-modal", anchor)
                        .modal_surface(self.workspace.boxy_layout())
                        .width(width)
                        .gap(0.)
                        .priority(80)
                        .on_dismiss(move |window, cx| {
                            let _ =
                                weak.update(cx, |this, cx| this.close_project_switcher(window, cx));
                        })
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .flex_col()
                                .child(div().w_full().h(px(height)).child(open.picker.clone()))
                                .child(
                                    div()
                                        .px_4()
                                        .py_2()
                                        .border_t_1()
                                        .border_color(content(0.07))
                                        .text_size(px(10.))
                                        .text_color(content(0.35))
                                        .child("↑ ↓ navigate    ↵ switch    Esc close"),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
    /// Jumps across projects to the next session waiting on approval/question,
    /// else finished unseen, else actively working.
    pub(super) fn focus_next_attention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut ranked: Vec<(u8, usize, i64)> = self
            .order
            .iter()
            .enumerate()
            .filter_map(|(ix, &id)| {
                let info = self.session_metadata(id, cx);
                if info.summary.archived {
                    return None;
                }
                let tier = if info.needs_approval() {
                    0
                } else if self.unseen_finished.contains(&id) {
                    1
                } else if info.busy || self.busy_sessions.contains(&id) {
                    2
                } else {
                    return None;
                };
                Some((tier, ix, id))
            })
            .collect();
        if ranked.is_empty() {
            return;
        }
        ranked.sort_by_key(|&(tier, ix, _)| (tier, ix));
        let ordered: Vec<i64> = ranked.into_iter().map(|(_, _, id)| id).collect();
        let next = self
            .workspace
            .active
            .and_then(|active| ordered.iter().position(|&id| id == active))
            .map(|pos| ordered[(pos + 1) % ordered.len()])
            .unwrap_or(ordered[0]);
        self.open(next, window, cx);
    }
    pub(super) fn close_quick_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.quick_open.take() {
            if let Some(restore) = open.restore {
                window.focus(&restore, cx);
            } else {
                self.focus_active(window, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn open_quick_open(
        &mut self,
        palette: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let restore = self
            .quick_open
            .as_ref()
            .and_then(|o| o.restore.clone())
            .or_else(|| window.focused(cx));
        self.close_menu(cx);
        self.close_preview(cx);
        let picker = cx.new(|cx| QuickOpen::new(self.working_copy().to_owned(), palette, cx));
        let events = cx.subscribe_in(&picker, window, |this, _, event: &Picked, window, cx| {
            this.close_quick_open(window, cx);
            match event {
                Picked::File(path) => {
                    let cwd = this.working_copy().to_owned();
                    this.open_review(
                        crate::review::ReviewTab::File {
                            cwd,
                            path: path.clone(),
                        },
                        window,
                        cx,
                    );
                }
                Picked::Command(command) => match command {
                    Command::New => window.dispatch_action(Box::new(NewCodex), cx),
                    Command::SwitchProject => window.dispatch_action(Box::new(SwitchProject), cx),
                    Command::Project => window.dispatch_action(Box::new(OpenProject), cx),
                    Command::NextAttention => {
                        window.dispatch_action(Box::new(NextAttentionSession), cx)
                    }
                    Command::Model => window.dispatch_action(Box::new(SwitchModel), cx),
                    Command::Settings => window.dispatch_action(Box::new(OpenSettings), cx),
                    Command::Sidebar => window.dispatch_action(Box::new(ToggleSidebar), cx),
                    Command::Panel => window.dispatch_action(Box::new(ToggleRightPanel), cx),
                    Command::Terminal => window.dispatch_action(Box::new(ToggleTerminal), cx),
                    Command::Layout => window.dispatch_action(Box::new(ToggleLayout), cx),
                    Command::Plan | Command::Operator | Command::Orchestrator => {
                        if let Some(view) =
                            this.workspace.active.and_then(|id| this.sessions.get(&id))
                        {
                            view.update(cx, |v, cx| {
                                v.toggle_mode(
                                    match command {
                                        Command::Plan => "plan",
                                        Command::Operator => "operator",
                                        _ => "orchestrator",
                                    },
                                    cx,
                                )
                            });
                        }
                    }
                },
                Picked::Dismiss => (),
            }
        });
        window.focus(&picker.focus_handle(cx), cx);
        self.quick_open = Some(Open {
            picker,
            restore,
            _events: events,
        });
        cx.notify();
    }
    pub(super) fn quick_open_modal(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.quick_open.as_ref()?;
        let viewport = window.viewport_size();
        let width = 560f32.min(viewport.width.as_f32() - 32.);
        let anchor = Anchor::Point(gpui::point(
            px((viewport.width.as_f32() - width) / 2.),
            px((viewport.height.as_f32() * 0.16).max(32.)),
        ));
        let weak = cx.weak_entity();
        Some(
            div()
                .absolute()
                .size_full()
                .child(crate::modal::scrim("quick-open-scrim"))
                .child(
                    popover("quick-open-modal", anchor)
                        .modal_surface(self.workspace.boxy_layout())
                        .width(width)
                        .gap(0.)
                        .priority(80)
                        .on_dismiss(move |window, cx| {
                            let _ = weak.update(cx, |this, cx| this.close_quick_open(window, cx));
                        })
                        .child(open.picker.clone()),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;
    #[gpui::test]
    fn titlebar_search_opens_files_and_sidebar_search_opens_global_search(cx: &mut TestAppContext) {
        let (window, _, active) = crate::shell::tests::window(cx);
        window
            .update(cx, |shell, _, cx| {
                let input = shell.sessions[&active].read(cx).input.clone();
                input.update(cx, |input, cx| input.set_text("keep this draft".into(), cx));
            })
            .unwrap();
        let visual = &mut gpui::VisualTestContext::from_window(window.into(), cx);
        for classic in [false, true] {
            window
                .update(visual, |shell, _, cx| {
                    shell.workspace.classic_layout = classic;
                    shell.invalidate_chrome(cx);
                    cx.notify();
                })
                .unwrap();
            visual.run_until_parked();
            let search = visual.debug_bounds("titlebar-file-search").unwrap();
            visual.simulate_click(search.center(), Default::default());
            visual.run_until_parked();
            window
                .update(visual, |shell, w, cx| {
                    assert!(shell.quick_open.is_some());
                    assert!(shell.app_search.is_none());
                    assert_eq!(
                        shell.sessions[&active].read(cx).input.read(cx).content,
                        "keep this draft"
                    );
                    shell.close_quick_open(w, cx);
                })
                .unwrap();
            visual.run_until_parked();
            let search = visual
                .debug_bounds(if classic {
                    "sidebar-search-field"
                } else {
                    "sidebar-search-button"
                })
                .unwrap();
            visual.simulate_click(search.center(), Default::default());
            visual.run_until_parked();
            window
                .update(visual, |shell, w, cx| {
                    assert!(shell.app_search.is_some());
                    assert!(shell.quick_open.is_none());
                    shell.close_app_search(w, cx);
                })
                .unwrap();
            visual.run_until_parked();
        }
    }
    #[gpui::test]
    fn cmd_p_and_command_palette_preserve_the_composer_draft(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::input::bind(cx);
            super::super::bind_keys(cx);
            crate::popover::bind(cx);
        });
        let (window, _, active) = crate::shell::tests::window(cx);
        window
            .update(cx, |shell, w, cx| {
                let input = shell.sessions[&active].read(cx).input.clone();
                input.update(cx, |i, cx| i.set_text("keep this draft".into(), cx));
                w.focus(&input.focus_handle(cx), cx);
            })
            .unwrap();
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        cx.simulate_keystrokes(window.into(), &format!("{modifier}-p"));
        cx.run_until_parked();
        window
            .update(cx, |shell, _, _| assert!(shell.quick_open.is_some()))
            .unwrap();
        cx.simulate_keystrokes(window.into(), "escape");
        cx.run_until_parked();
        window
            .update(cx, |shell, w, cx| {
                assert!(shell.quick_open.is_none());
                let input = &shell.sessions[&active].read(cx).input;
                assert_eq!(input.read(cx).content, "keep this draft");
                assert!(input.focus_handle(cx).is_focused(w));
            })
            .unwrap();
        cx.simulate_keystrokes(window.into(), &format!("{modifier}-shift-p"));
        cx.run_until_parked();
        window
            .update(cx, |shell, _, cx| {
                assert_eq!(
                    shell
                        .quick_open
                        .as_ref()
                        .unwrap()
                        .picker
                        .read(cx)
                        .search
                        .read(cx)
                        .content,
                    ">"
                )
            })
            .unwrap();
    }
    #[gpui::test]
    fn project_switcher_shortcut_toggles_between_recent_projects_and_preserves_draft(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::input::bind(cx);
            super::super::bind_keys(cx);
            crate::popover::bind(cx);
            cx.set_reduce_motion(true);
        });
        let (window, _, active) = crate::shell::tests::window(cx);
        let initial = window
            .update(cx, |shell, w, cx| {
                let input = shell.sessions[&active].read(cx).input.clone();
                input.update(cx, |i, cx| i.set_text("keep draft".into(), cx));
                w.focus(&input.focus_handle(cx), cx);
                shell.workspace.project.clone()
            })
            .unwrap();
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        // Open switcher and dismiss with Escape: focus and draft stay intact.
        cx.simulate_keystrokes(window.into(), &format!("{modifier}-shift-o"));
        cx.run_until_parked();
        window
            .update(cx, |shell, _, _| assert!(shell.project_switcher.is_some()))
            .unwrap();
        cx.simulate_keystrokes(window.into(), "escape");
        cx.run_until_parked();
        window
            .update(cx, |shell, w, cx| {
                assert!(shell.project_switcher.is_none());
                let input = &shell.sessions[&active].read(cx).input;
                assert_eq!(input.read(cx).content, "keep draft");
                assert!(input.focus_handle(cx).is_focused(w));
            })
            .unwrap();
        // Open switcher and press Enter: flips directly to the previous/other project.
        cx.simulate_keystrokes(window.into(), &format!("{modifier}-shift-o"));
        cx.run_until_parked();
        cx.simulate_keystrokes(window.into(), "enter");
        cx.run_until_parked();
        let switched = window
            .update(cx, |shell, _, _| {
                assert!(shell.project_switcher.is_none());
                assert_ne!(shell.workspace.project, initial);
                shell.workspace.project.clone()
            })
            .unwrap();
        // Press shortcut + Enter again: MRU flips straight back to the initial project.
        cx.simulate_keystrokes(window.into(), &format!("{modifier}-shift-o"));
        cx.run_until_parked();
        cx.simulate_keystrokes(window.into(), "enter");
        cx.run_until_parked();
        window
            .update(cx, |shell, _, _| {
                assert_eq!(shell.workspace.project, initial);
                assert_eq!(shell.workspace.projects_by_mru()[1], switched);
            })
            .unwrap();
    }
    #[gpui::test]
    fn next_attention_shortcut_jumps_to_waiting_then_unseen_across_projects(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| {
            crate::input::bind(cx);
            super::super::bind_keys(cx);
            crate::popover::bind(cx);
            cx.set_reduce_motion(true);
        });
        let (window, other_project_session, active) = crate::shell::tests::window(cx);
        window
            .update(cx, |shell, _, _| {
                shell.unseen_finished.insert(other_project_session);
                assert_eq!(shell.workspace.active, Some(active));
            })
            .unwrap();
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        cx.simulate_keystrokes(window.into(), &format!("{modifier}-shift-u"));
        cx.run_until_parked();
        window
            .update(cx, |shell, _, _| {
                assert_eq!(shell.workspace.active, Some(other_project_session));
                assert_eq!(shell.workspace.project, "/work/another-project");
            })
            .unwrap();
    }
}
