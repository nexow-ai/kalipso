# Settings and files

kalipso-cli has no settings screen: everything you pick in the footer's popovers is remembered as
you pick it, and each project reopens as you left it. This page lists what is kept where, the
environment variables it reads, and what it writes outside its own folder.

## What's remembered

- **Everywhere:** the theme and accent, the model and effort new Claude tabs start with, whether
  Claude suggests code as you type, whether the Explorer shows dotfiles and ignored files, the pane
  sizes, the window's opacity in the Kalipso window, whether the footer shows market quotes and
  their timeframe, and whether to check for updates.
- **Per project:** the files open in the editor, each at its cursor, and the Terminal pane's tabs,
  Claude's with their conversations (see [Sessions that come back](agents.md#sessions-that-come-back)),
  and which language servers you've allowed to start.

## Where files live

| Path | What |
|---|---|
| `~/.config/kalipso/config.json` | The settings. Under `$XDG_CONFIG_HOME/kalipso` when that's set |
| `~/.config/kalipso/sessions/` | One file per project: its open files and tabs, saved as they change |
| `~/.config/kalipso/window.json` | The Kalipso window's tabs, each a project, a shell's folder or the welcome, with its title and how its panes were split, each terminal by its folder and what it was running: the window reopens them when it starts |
| `~/.config/kalipso/update-answered` | The release you last said yes or no to in the Kalipso window, so its other tabs stop asking |
| `~/.config/kalipso/shell/zsh/` | The startup files zsh tabs and the Kalipso window's zsh start with: they run yours, then add the git branch to the prompt |
| `~/.claude/ide/<port>.lock` | While kalipso-cli runs: how Claude Code finds the editor. Only your user can read it, and it's removed on quit |
| `~/.local/bin/kalipso-cli` | The program. See [Installation](installation.md#uninstalling) for the Kalipso program's files |

Claude Code and the other agents keep their own settings, logins and conversations in their own
folders, such as `~/.claude` and `~/.codex`. Kalipso reads Claude's to resume conversations and list
skills.

## config.json

The file is JSON, written whenever a setting changes. Every key is optional; a missing one takes its
default.

| Key | Set from | Default |
|---|---|---|
| `theme` | **Theme** popover: a theme's name, or `"Terminal's own"` | The terminal's own colors |
| `accent` | **Theme** popover: `Cyan`, `Magenta`, `Green`, `Yellow`, `Blue` or `Red` | `"Cyan"` |
| `claude_model` | **Claude** popover | `"claude-opus-5-5"` |
| `claude_effort` | **Claude** popover: `low`, `medium`, `high`, `xhigh` or `max` | `"xhigh"` |
| `ai_complete` | **Claude** popover: "Suggest code as you type" | `false` |
| `show_hidden` | `.` in the Files tab, or the **Layout** popover | `true` |
| `panes` | Dragging a border, Alt+Shift+←/→ outside the Kalipso window, or a layout: `{"files": …, "claude": …}`, each a share of the width. Hidden panes and a zoom aren't kept | The default layout |
| `opacity` | **Layout** popover, in the Kalipso window: 40, 55, 70, 85 or 100, and by hand 10 to 100 | `70` |
| `market_quotes` | **Layout** or **Markets** popover | `true` |
| `market_timeframe` | **Markets** popover's tabs: `H1`, `H4`, `D1`, `WK`, `MN`, `QT`, `ST`, `YR`, `Y3`, `Y5` or `Y10` | `"D1"` |
| `auto_update` | The version button's popover | `true` |
| `trusted_servers` | The language-server prompt: `{"/path/to/project": ["rust-analyzer", …]}` | `{}` |

You can edit it while kalipso-cli isn't running. To start over, delete it; to forget a project's
tabs and files, delete its file in `sessions/`, and to have the Kalipso window start without its
tabs, delete `window.json`.

## Environment variables

kalipso-cli reads:

| Variable | Used for |
|---|---|
| `XDG_CONFIG_HOME` | Where its settings live |
| `CLAUDE_CONFIG_DIR` | Claude Code's folder, `~/.claude` by default: its IDE lock files, conversations and skills |
| `SHELL` | The program terminal tabs run, and the shell asked for an agent's `PATH` |
| `PATH` | Where it looks for `git`, `gh`, `curl`, the agents and the language servers |
| `TERM_PROGRAM` | `WezTerm` or `ghostty` turns on the Explorer's Nerd Font icons |
| `KALIPSO_APP` | Set by the Kalipso program: kalipso-cli runs in its window, so it offers the window's opacity, splits, new project tabs and windows, lets Alt+←/→ walk on into the splits, shows icons and closes and reopens the window with all its tabs after an update |
| `KALIPSO_WELCOME` | Set by the window for a new project tab, and by Alt+O: kalipso-cli opens on the welcome, whatever folder it starts in |
| `KALIPSO_FRESH` | Set by the window on a duplicated project tab: it starts afresh, with Claude Code in a new conversation, and neither reopens nor saves the project's session, which stays the first tab's |
| `KALIPSO_CONTINUE` | Set when kalipso-cli reopens after an update: Claude Code continues the conversation it had open |
| `KALIPSO_RESUME` | Set by the window on a terminal it reopens: the program it was running. If that's a coding agent that can, `kalipso-cli --shell` has it pick up its last session there, typed at the shell's first prompt, in zsh and bash |

Every Terminal pane tab gets `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=kalipso`,
and the `CLAUDE_CODE_SSE_PORT` and `ENABLE_IDE_INTEGRATION` that point Claude Code at the editor. It
loses `TMUX` and `TMUX_PANE`, as the tab is its program's terminal even when kalipso-cli runs in
tmux. zsh tabs start with a `ZDOTDIR` of kalipso-cli's own, `~/.config/kalipso/shell/zsh`, whose
files run yours and then add the git branch to the prompt, and bash tabs with a `PROMPT_COMMAND`
that adds it. Language servers start without the Anthropic, OpenAI, xAI and OpenRouter API keys, or
`ANTHROPIC_AUTH_TOKEN`, in their environment: see [Consent](language-servers.md#consent).

## Terminal user variables

kalipso-cli tells the terminal about itself with WezTerm's user variables, which other terminals
ignore:

- `KALIPSO` is `1` while kalipso-cli runs, so a WezTerm config can pass the Alt keys through to it
  only then. See [Troubleshooting](troubleshooting.md#wezterm).
- The Kalipso window's `kalipso.lua` follows the rest. `KALIPSO_ROOT`, the project's folder,
  `KALIPSO_UNSAVED`, `1` while files are unsaved, and `KALIPSO_AGENTS`, what its agents are doing,
  go into the tab record, `window.json`. `KALIPSO_TABS` is `1` while kalipso-cli draws the window's
  project tabs on its top row, so WezTerm's own tab bar hides. `KALIPSO_SPLIT` is the Terminal
  pane's half in front while it's split. Then `KALIPSO_OPACITY`, the **Layout** popover's
  opacity; `KALIPSO_THEME`, the theme, so its splits wear it too; `KALIPSO_DO`, a split, a new
  project tab or window, or the next or previous one; and `KALIPSO_EDGE`, set when Alt+←/→, held
  or tapped before the arrow, would leave kalipso-cli's tabs or panes for a split.

## What it writes elsewhere

Besides its own folder and the IDE lock file, kalipso-cli writes only when you ask it to:

- **Skills:** turning a skill on or off edits that agent's own settings file, as listed in
  [Skills](agents.md#skills).
- **Files:** the Files tab's actions, and deletes go to the system's Trash.
- **Git:** commits, branches, tags and pushes, with your own git and identity.
- **Installers:** an agent's or language server's install runs only when you say yes.

## Network

kalipso-cli makes two kinds of requests of its own, and both can be turned off:

- **Updates:** a request to github.com every hour, to see the latest release's tag. Turn it off in
  the popover of the version button at the right end of the footer.
- **Market quotes:** four requests to Yahoo Finance every minute, for the footer's quotes: the same
  symbols for everyone. Turn them off in the **Layout** or **Markets** popover.

The agents, and the `claude -p` that writes commits and answers Ctrl+K, talk to their own providers
as they do outside Kalipso. There is no telemetry and no account. Every request is listed on the
[privacy page](https://kalipso.sh/privacy/).
