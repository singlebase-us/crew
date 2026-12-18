# Changelog

All notable changes to crew are recorded here, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions are `x.y.z`
(0.x: an incompatible change bumps the minor number). The section of a release is
the text of its GitHub Release, so write entries for users.

## [Unreleased]

## [0.1.0] - 2026-12-18

crew turns the coding agents you already use (pi, Claude Code, Codex) into a team: a Commander splits the work, staff do it in their own terminals and Git worktrees, and results come back for review. This is the first public release.

### Highlights

- **A team, not a pile of terminals.** Hire staff backed by pi, Claude Code or Codex, each with a profile: role, model, pinned skills (pi and Claude Code) and MCP servers.
- **Dispatch, report, review.** Give Commander a task and it splits the work across staff. Each staff member works in its own herdr-core (`hc`) terminal, optionally in a separate Git worktree, and reports through the reporting tree for Commander to accept.
- **See who is doing what.** The team flow shows who reports to whom, who is on duty and what each person is working on. Status comes from `hc` and the links come from who messaged whom in the session files; conversation text is never read.
- **Memory that carries over.** Staff write their own project memory; it is filtered per project, bounded, logged and undoable, and comes back the next time they go on duty.
- **A desktop workspace.** Tabs and split panes put agent terminals, staff profiles, memory and the team flow side by side.
- **Install in one line, update in place.** One-line installers for Linux and Windows, with self-updates from the CLI (`crew update`) and the app.

### Added

- Staff profiles, hiring and per-project availability for pi, Claude Code and Codex (`crew hire`, `crew staff`).
- Task dispatch into new `hc` terminals with a reporting tree, worktree assignment and on-duty labels (`crew dispatch`, `crew report-to`, `crew doing`, `crew brief`, `crew accept`).
- Team flow in the crew app: reporting lines, on-duty status and live work labels.
- Staff memory written by the staff member itself through `crew mcp`, filtered per project on injection, with limits, a change log and undo (`crew mem`).
- Session revival after a machine or WSL restart (`crew revive --all`).
- The crew desktop app: agent terminals, staff profiles, memory, the team flow, a worktree changes view, keyboard shortcuts and page themes.
- A built-in backend for the crew app (no port, no daemon) and a stdio MCP server (`crew mcp`) for staff.
- One-line installers for Linux and Windows with SHA-256 verification, and self-updates from the CLI and the desktop app.
- The Linux archive and Windows installer include the MIT license and third-party license notices.

### Platforms

Windows desktop app (includes the CLI) and Linux CLI. macOS builds are not part of this release.

### Good to know

- crew needs herdr-core's `hc` and at least one of pi, Claude Code or Codex. The crew app offers to install `hc` if it cannot find it.
- The Windows installer is not code-signed yet; Windows may show a warning before it runs.
