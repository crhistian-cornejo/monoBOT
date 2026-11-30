# monoBOT 0.0.14

## New

- **Simple coding subagents (`monocode_delegate`).** Ordinary local coding chats can now launch cross-provider, background, or Git-worktree subagents through a compact 4-tool MCP server (`orchestrator_capabilities`, `delegate_task`, `task_status`, `task_cancel`), with automatic wake-up reports, persistence across restarts, and one-click **Apply** / **Discard** for worktree changes.
- **Unified Subagent Bar & Agents tab integration.** Native harness subagents and delegated subagents appear together above the composer (with collapsible finished items and cached rendering) and inside the **Agents** tab in the right panel. When a hidden delegated subagent asks for approval, its parent chat rises straight into **Needs you** in the sidebar.
- **Trackpad & wheel scrolling in the iOS Simulator.** Scroll natively inside the Simulator tab with coalesced fast swipes.

## Improved

- **A dramatically faster iOS Simulator.** The XCUITest runner now uses HTTP/1.1 keep-alive with `TCP_NODELAY`, in-memory runner caching, cached Objective-C gesture dispatch, **FastTouch swipes** (skipping XCUITest's ~1 s idle wait on drags and scrolls), faster 15 ms taps, background pre-warming as soon as the Simulator tab opens, and cached native layer geometry so unchanged frames skip CoreAnimation work.
- **Lower token usage & faster delegation.** Removed duplicate MCP instruction injection, compacted delegation schemas and `orchestrator_capabilities` output (cache-first discovery, available harnesses only), and enabled cache-first model lookups when starting subagents.
- **More resilient Devin, Claude, and Antigravity connections.** Stale warm parked processes now automatically retry once cold before failing a turn; Devin reads `DEVIN_API_KEY` / `WINDSURF_API_KEY` and macOS `Application Support` credentials; Devin and Antigravity gain more forgiving cold-start timeouts, obsolete-option tolerance, stale-session recovery, and ACP auto-approval for `monocode_delegate`.

## Fixed

- **Delegation lifecycle edge cases.** Fixed stuck `unseen_finished` badges on hidden delegated children, immediate-failure settlement before `seen_busy`, deleted parent/child cleanup races, `"Ready\n"` prefixes in summaries, and `sweep_worktrees` protection for active delegated worktrees.

## Updates

monoBOT checks for updates when it opens and every four hours. A new version
downloads by itself; restart to install it. On Windows it also installs when
you quit. If an update can't finish, the sidebar offers the installer to
download by hand.

## Before you install

- This release is for macOS and Windows. Linux builds are paused.
- macOS is the main verified platform for the app itself. Windows still needs
  wider runtime testing; see [known limitations](../in-progress/limitations.md).
