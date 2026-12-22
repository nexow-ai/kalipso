# Kalipso documentation

**>_ Kalipso** is a multi-agent open-source IDE for the terminal, built with [WezTerm](https://wezterm.org) and
[Ratatui](https://ratatui.rs):
an alternative to Cursor and VS Code where Claude Code, Codex, Antigravity CLI, OpenCode, Copilot CLI
and seven more coding agents work side by side, in as many sessions as you like, mixing tools,
models and skills.

It is two separate programs that work well together.

| Program | What it is | Platforms |
|---|---|---|
| **Kalipso** | A desktop terminal: [WezTerm](https://wezterm.org) with a curated configuration, twenty live-switchable themes and FiraCode Nerd Font. Nothing else to install. | Linux x86_64, Apple silicon macOS, Windows x86_64 |
| **kalipso-cli** | A VS Code/Cursor-style IDE that runs entirely in a terminal: project files, git changes and history, an editor, and a pane of agent sessions, as many as you like: [Claude Code](https://claude.com/claude-code), [Codex](https://github.com/openai/codex), ten other coding agents' CLIs and plain terminals. | Linux x86_64, Apple silicon macOS, Windows through WSL |

```
┌ 1 Explorer ┬ 2 Editor ─────┬ 3 Terminal ──────────────────────┐
│            │               │ 1 claude  2 claude  3 codex  4 … │
│            │               │ > _                              │
│            │               │                                  │
└────────────┴───────────────┴──────────────────────────────────┘
```

## Many agents, one window

The Terminal pane runs as many sessions as you like, and each is its own: a different coding agent,
or the same one on another task or model, with that agent's skills, on its own branch.

- **Twelve agents:** Claude Code, Codex, Antigravity CLI, OpenCode, Copilot CLI, Aider, Qwen Code,
  Cursor CLI, Amp, Crush, Goose and Droid, plus plain terminals. Alt+T picks one for a new tab, and a
  missing one offers its official installer.
- **Any model:** each Claude Code tab starts on the model and effort you choose, from Fable 5.2 to
  Haiku 5.5, and the other agents use their own models and providers.
- **Their skills:** one popover lists every agent's skills, types one into the right tab, and turns
  it on or off in that agent's own settings.
- **Sessions that come back:** reopen Kalipso and each agent picks up where it left off, all but Amp,
  which starts a new thread.
- **Work that carries on:** after a crash, a reboot or an update, one question tells every agent
  that was interrupted, in every project, to continue.
- **At a glance:** each tab's mark says whether its agent is working (`●`), waits on you (`?`), has
  finished (`✓`) or failed (`✗`), and the window's project tabs show them too.

Each agent runs unmodified, with your own login, settings and permission rules. See
[Coding agents](agents.md) and the [team of agents](tutorials/03-agents.md) tutorial.

## The pieces

A few words the rest of these docs use:

- **Panes:** kalipso-cli's three columns, **1 Explorer**, **2 Editor** and **3 Terminal**. The focused
  one has the accent-colored border.
- **Tabs:** each pane's. The Explorer has Files, Changes and History; the editor a tab per open file; the
  Terminal pane one per session. Alt+←/→ walk through all of them in a row.
- **The footer:** the row of buttons under the panes. Those with a ▴ open a **popover** of commands
  and settings: Project, Keys, Claude, Skills, Git, Layout, Theme and Stats, then the market quotes,
  the branch and the version.
- **F1:** every command, with its keys, to filter and run.
- **The welcome:** what kalipso-cli shows when it has no project to open, and after Alt+O.
- **Project tabs:** the Kalipso window's own tabs, one project in each, with its own kalipso-cli and
  session. Ctrl+Shift+T opens one; tap AltGr, then ←, → or a number, to switch. See
  [Several projects in one window](desktop.md#several-projects-in-one-window).
- **Kalipso** and **kalipso-cli:** the desktop program, a terminal window, and the IDE that runs in
  it or in any other terminal.

## Where to go

| If you want to... | Read |
|---|---|
| Install or update either program | [Installation](installation.md) |
| Know what the desktop program does and how to remove it | [Kalipso desktop](desktop.md) |
| Work on several projects at once, in project tabs | [Several projects in one window](desktop.md#several-projects-in-one-window) |
| Find your way around the panes, the footer and the themes | [Using kalipso-cli](cli.md) |
| Edit, preview, and ask Claude about the code in front of you | [Editor](editor.md) |
| Make, move, rename and delete files | [Explorer](files.md) |
| Commit, compare branches, open pull requests, read the history | [Git](git.md) |
| Run several agents at once, with their own models and skills | [Coding agents](agents.md) |
| Look up a key | [Keyboard shortcuts](keys.md) |
| Get go-to-definition and diagnostics | [Language servers](language-servers.md) |
| Know what's saved where, and which requests Kalipso makes | [Settings and files](configuration.md) |
| Fix Alt keys, tmux, WezTerm or Windows problems | [Troubleshooting](troubleshooting.md) |
| Get a quick answer | [FAQ](faq.md) |
| Build, test, release, or add an agent or a theme | [Development](development.md) |

New here? Start with [Your first session](tutorials/01-first-session.md). The tutorials are short
walks with real keys to press, five to ten minutes each.

## Platform status

| | Linux | macOS | Windows |
|---|---|---|---|
| Kalipso | tested | not run by hand | not run by hand |
| kalipso-cli | tested | test suite passes, not run by hand | WSL only |
