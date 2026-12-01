# monoBOT documentation

Documents are sorted by state. When something is finished, update its document
and move it from `in-progress/` to `done/`; when a document only records how
things were, move it to `old/`.

## done/ — works today

| Document | About |
| --- | --- |
| [desktop.md](done/desktop.md) | Running, building and checking the desktop app; data paths and fixtures |
| [architecture.md](done/architecture.md) | Crate boundaries, rendering rules and the pinned GPUI patches |
| [building.md](done/building.md) | Platform prerequisites, `cargo xtask`, packages, releases and update signing |
| [install.md](done/install.md) | Installing the Linux packages |
| [providers.md](done/providers.md) | Installing and signing in to each agent CLI |
| [code-harness.md](done/code-harness.md) | What monoBOT adds around a coding agent: context sent once, large attachments, loop reminders, `/goal` |
| [remote-access.md](done/remote-access.md) | The remote host over SSH, its protocol and packaging |
| [agent-access.md](done/agent-access.md) | `/operator` and the `monobot app` actions agents can call |
| [agent-teams.md](done/agent-teams.md) | Specialist bots and the coordinating orchestrator |
| [research-web.md](done/research-web.md) | What agents can do on the web: search, read, download, papers |
| [jira.md](done/jira.md) | The Jira Cloud inbox |
| [mermaid.md](done/mermaid.md) | Mermaid diagrams in Markdown and chats |
| [visuals.md](done/visuals.md) | Interactive session visuals |
| [release-notes.md](done/release-notes.md) | Notes used for the next GitHub release |

## in-progress/ — open work

| Document | About |
| --- | --- |
| [tauri-gap-audit.md](in-progress/tauri-gap-audit.md) | What the removed Tauri app did that the native app still lacks, by priority |
| [port-plan.md](in-progress/port-plan.md) | The phased plan and its progress table |
| [limitations.md](in-progress/limitations.md) | Known limits and what still needs runtime checks, per area and platform |
| [mail-workspace.md](in-progress/mail-workspace.md) | Mail, bot inboxes and agenda with Cloudflare and Mailflare; deployment checklist |
| [swarm.md](in-progress/swarm.md) | `/swarm`: parallel agents on a live board (Board, Members, Graph); phase 1 built, what is left and the full plan |
| [workstreams.md](in-progress/workstreams.md) | Workstreams (beta): multi-day work run by an orchestrator |
| [ivy-review.md](in-progress/ivy-review.md) | What to take from IVY: harness and agent gaps, Decider, live and group calls, dictation |
| [performance-audit.md](in-progress/performance-audit.md) | Audit of Nov 9: measured cost at rest and at work, what was fixed in live calls, the notch and polling, what is left, and what macOS 27 adds |
| [ios-simulator.md](in-progress/ios-simulator.md) | iOS Simulator inside monoBOT: how Claude's desktop app does it (helper, IOSurface panel, Indigo/DTUHID input, xcodebuild) and the plan for GPUI |
| [notch.md](in-progress/notch.md) | The notch on macOS and Windows: what is built, checked and next |
| [system-dictation.md](in-progress/system-dictation.md) | Dictate anywhere with Ctrl+Space: the global hook, the notch's dictation wings, paste into the app in front, the window that closes to the background; phases 0–3 and 5 built, macOS not compiled, phase 4 (transcribe.cpp) left |
| [voice-and-hands.md](in-progress/voice-and-hands.md) | Voice: done so far are the Neural Engine ear, call fixes, Settings › Voice, Gemini Live and Phonic calls, and Mac actions; done too are JOSIE-style turns with Smart Turn; left are speaker echo, the wake word and CUA |
| [capy-ui.md](in-progress/capy-ui.md) | One interface for code and personal agents after Capy 0.9: model picker and Chief for every provider done; the single shell, composer, monos as subagents, transcript and tokens planned in phases |
| [yoji-roadmap.md](in-progress/yoji-roadmap.md) | Ideas taken from Yoji: Captain decision and ship cards, In flight, Tasks with quick add, the day and week calendar with habits and planned tasks, Now & Next, hiding the notch and native links; what is left |
| [claude-code-review.md](in-progress/claude-code-review.md) | What the Claude desktop Code tab does that monoBOT lacks: the iOS Simulator as a native view beside the chat (inspector, action history, logs) and ten ranked features |
| [ui-ux-audit.md](in-progress/ui-ux-audit.md) | UI/UX audit of Nov 17 against app-screen rules and Apple's guidelines: status colours, corners, system font and accent fixed; native menus, vibrancy and session-attention ideas from T3 Code, Synara and Capy left |
| [agents-tab.md](in-progress/agents-tab.md) | The Agents tab and the effort shimmer, built Nov 11: pending runtime checks and unrelated test failures already on main |

## old/ — history

| Document | About |
| --- | --- |
| [verification.md](old/verification.md) | Dated records of checks, including the Tauri era |
| [ui-parity-followup.md](old/ui-parity-followup.md) | A finished round of UI parity fixes |
| [macos-review.md](old/macos-review.md) | macOS checklist written for the Tauri app |

`assets/` holds the screenshot, the visual examples used by fixtures and the
third-party license texts referenced from [NOTICE](../NOTICE).

Other READMEs: [mobile](../mobile/README.md), [remote host](../host/README.md),
[mail Worker](../deploy/cloudflare-mail/README.md),
[update Worker](../deploy/cloudflare-updates/README.md),
[generators](../scripts/generators/README.md).
