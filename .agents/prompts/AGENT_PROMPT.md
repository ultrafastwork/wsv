# Agent Prompt

## Instructions for Next AI Agent

> [!IMPORTANT]
> Read `AGENTS.md` first. It contains the global project rules and conventions.

> [!IMPORTANT]
> Always use PowerShell 7 (`pwsh`), never Windows PowerShell (`powershell.exe`), both in code and in commands.

> [!IMPORTANT]
> Keep every stack (Nginx, PHP, MySQL 8, Redis, Valkey, Mailpit) on its newest version, and keep all crates on their latest versions, including major updates.

## Task

Waiting for user's instruction.

## Context

- `wsv-gui` was redesigned as Direction A, "Control room", and released as v0.3.0. v0.3.1: the app checks for updates in the background (hourly with the window open, every 6 hours in the tray) and shows a newer wsv in the tray menu, its tooltip and a Windows notification; see `.agents/tasks/PROGRESS_HANDOFF.md`.
- v0.3.4 is the latest release: the sidebar's **Update & restart** button. v0.3.3: only sites wsv made are listed, the generated admin password is shown after a site is created, site names are lower case.
- Unreleased on `main`: a new site's page keeps its generated admin password in a card until it is saved; Settings is laid out as one card per group.
- Open: the MySQL 9.7 LTS line is not in the catalog; the tray's optional site list (ask the user first).
- To drive the real window, start `wsv-gui` from the app's terminal panel, not the agent's shell (its windows stay hidden); see the handoff's Notes.