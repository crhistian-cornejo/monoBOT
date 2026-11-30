//! ChatPage.
use crate::settings::SettingsView;
use gpui::{AnyElement, Context};

impl SettingsView {
    pub(super) fn chat_page(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = self.prefs.clone();
        let transcript = vec![
            self.row(
                Some("transcript-layout"),
                true,
                "Transcript layout",
                Some("Show prompts at full width or as right-aligned chat bubbles.".into()),
                vec![self.segmented(
                    "transcript-layout",
                    "Transcript layout",
                    &p.transcript_layout,
                    &[("full", "Full width"), ("chat", "Chat")],
                    cx,
                    |this, v, cx| this.update(cx, |p| p.transcript_layout = v.into()),
                )],
            ),
            self.row(
                Some("anchor-prompts"),
                false,
                "Anchor prompts to top",
                Some("Place new prompts at the top, with replies below.".into()),
                vec![self.toggle(
                    "anchor-prompts",
                    "Anchor prompts to top",
                    p.anchor_prompts,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.anchor_prompts = on),
                )],
            ),
            self.row(
                Some("paced-reveal"),
                false,
                "Smooth text reveal",
                Some("Reveal incoming text gradually.".into()),
                vec![self.toggle(
                    "paced-reveal",
                    "Smooth text reveal",
                    p.paced_reveal,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.paced_reveal = on),
                )],
            ),
            self.row(
                Some("collapse-tool-groups"),
                false,
                "Collapse tool groups",
                Some("Keep tool groups closed, even while they run. Click a group to see its steps.".into()),
                vec![self.toggle(
                    "collapse-tool-groups",
                    "Collapse tool groups",
                    p.collapse_tool_groups,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.collapse_tool_groups = on),
                )],
            ),
            self.row(
                Some("calm-work"),
                false,
                "Calm work",
                Some("While a reply works, show only what it is doing now. Click the line to see every step.".into()),
                vec![self.toggle(
                    "calm-work",
                    "Calm work",
                    p.calm_work,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.calm_work = on),
                )],
            ),
            self.row(
                Some("fold-finished-work"),
                false,
                "Fold finished work",
                Some("Fold a finished reply's tool calls under \"worked for\". Turn off to keep text and tool groups inline.".into()),
                vec![self.toggle(
                    "fold-finished-work",
                    "Fold finished work",
                    p.fold_finished_work,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.fold_finished_work = on),
                )],
            ),
            self.row(
                Some("tool-visibility"),
                false,
                "Tool visibility",
                Some("Which steps a reply shows: all of them, only the ones that failed, none, or Zen for prompts and answers alone.".into()),
                vec![self.segmented(
                    "tool-visibility",
                    "Tool visibility",
                    &p.tool_visibility,
                    &[
                        ("all", "All"),
                        ("failures", "Failures"),
                        ("none", "None"),
                        ("zen", "Zen"),
                    ],
                    cx,
                    |this, v, cx| this.update(cx, |p| p.tool_visibility = v.into()),
                )],
            ),
            self.row(
                Some("delegate-offer"),
                false,
                "Simple coding subagents",
                Some("Let coding chats delegate cross-provider, background, or worktree subagents through a 4-tool MCP server (orchestrator_capabilities, delegate_task, task_status, task_cancel).".into()),
                vec![self.toggle(
                    "delegate-offer",
                    "Simple coding subagents",
                    p.delegate_offer,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.delegate_offer = on),
                )],
            ),
            self.row(
                Some("swarm-offer"),
                false,
                "Let agents start swarms",
                Some("A coding chat may turn itself into a coordinator for a large task and hand parts to parallel agents, as /swarm does. Each works in its own temporary worktree.".into()),
                vec![self.toggle(
                    "swarm-offer",
                    "Let agents start swarms",
                    p.swarm_offer,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.swarm_offer = on),
                )],
            ),
            self.row(
                Some("chief-offer"),
                false,
                "Let chats hand work to your monos",
                Some("For a large task that splits into parallel parts, a chat on any provider may hand it to Chief, who gives each part to one of your code monos in its own chat and worktree, reviews their work and sends the chat one summary. New monos stay with you.".into()),
                vec![self.toggle(
                    "chief-offer",
                    "Let chats hand work to your monos",
                    p.chief_offer,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.chief_offer = on),
                )],
            ),
        ];
        let composer = vec![
            self.row(
                Some("follow-up"),
                true,
                "Follow-up behavior",
                Some("Queue follow-ups until the active turn finishes, or steer the active turn immediately.".into()),
                vec![self.segmented(
                    "follow-up",
                    "Follow-up behavior",
                    &p.follow_up,
                    &[("queue", "Queue"), ("steer", "Steer")],
                    cx,
                    |this, v, cx| this.update(cx, |p| p.follow_up = v.into()),
                )],
            ),
            self.row(
                Some("model-controls"),
                false,
                "Model controls",
                Some("Show model options beside the picker instead of inside the model menu.".into()),
                vec![self.segmented(
                    "model-controls",
                    "Model controls",
                    &p.model_controls,
                    &[("menu", "Menu"), ("beside", "Beside")],
                    cx,
                    |this, v, cx| this.update(cx, |p| p.model_controls = v.into()),
                )],
            ),
            self.row(
                Some("composer-autocorrect"),
                false,
                "Autocorrect",
                Some("Spell check and autocorrect prompts.".into()),
                vec![self.toggle(
                    "composer-autocorrect",
                    "Autocorrect",
                    p.autocorrect,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.autocorrect = on),
                )],
            ),
        ];
        let editor = vec![self.row(
            Some("format-on-save"),
            true,
            "Format on save",
            Some("Format supported files with Prettier before saving.".into()),
            vec![self.toggle(
                "format-on-save",
                "Format on save",
                p.format_on_save,
                false,
                cx,
                |this, on, cx| this.update(cx, |p| p.format_on_save = on),
            )],
        )];
        let review = vec![self.row(
            Some("diff-view"),
            true,
            "Diff view",
            Some("Review changes in the editor or in a combined diff.".into()),
            vec![self.segmented(
                "diff-view",
                "Diff view",
                &p.diff_view,
                &[("editor", "Editor"), ("unified", "Unified")],
                cx,
                |this, v, cx| this.update(cx, |p| p.diff_view = v.into()),
            )],
        )];
        let extras = vec![
            self.row(
                Some("composer-mascot"),
                true,
                "Composer mascot",
                Some("Show the project mascot while an agent works.".into()),
                vec![self.toggle(
                    "composer-mascot",
                    "Composer mascot",
                    p.composer_mascot,
                    false,
                    cx,
                    |this, on, cx| this.update(cx, |p| p.composer_mascot = on),
                )],
            ),
            self.row(
                Some("empty-session"),
                false,
                "Empty session",
                Some("Stir dithered ink, play a game, or leave it blank.".into()),
                vec![self.segmented(
                    "empty-session",
                    "Empty session",
                    &p.empty_session,
                    &[("ink", "Ink"), ("games", "Games"), ("none", "Off")],
                    cx,
                    |this, v, cx| this.update(cx, |p| p.empty_session = v.into()),
                )],
            ),
        ];
        vec![
            self.group(None, true, "Transcript", None, None, transcript),
            self.group(None, false, "Composer", None, None, composer),
            self.group(None, false, "Editor", None, None, editor),
            self.group(None, false, "Code review", None, None, review),
            self.group(None, false, "Extras", None, None, extras),
        ]
    }
}
