# Installation

Kalipso comes as two programs: **Kalipso**, the desktop window, and **kalipso-cli**, the IDE itself,
which also runs in any terminal on its own. One command installs them on Linux, macOS or Windows,
and from then on they keep themselves up to date: see [Updates](installation.md#updates).

## Kalipso (desktop)

**Linux x86_64 and Apple silicon Macs:**

```sh
curl -fsSL https://raw.githubusercontent.com/nexow-ai/kalipso/main/install.sh | sh
```

**Windows x86_64, in PowerShell:**

```powershell
irm https://raw.githubusercontent.com/nexow-ai/kalipso/main/install.ps1 | iex
```

Kalipso then appears with your applications, and `kalipso [directory]` opens a window from a shell.
On Linux and macOS, `install.sh` also installs
[kalipso-cli](installation.md#kalipso-cli-terminal-ide), which the window opens. See
[Kalipso desktop](desktop.md) for details and uninstalling.

## kalipso-cli (terminal IDE)

To install it on its own, for any terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/nexow-ai/kalipso/main/install-cli.sh | sh
```

This installs the latest release to `~/.local/bin` and adds that folder to your `PATH` if it isn't
there yet.

| Platform | Result |
|---|---|
| Linux x86_64, glibc 2.39 or newer (Ubuntu 24.04, Debian 13 and later) | Prebuilt binary |
| Apple silicon macOS | Prebuilt binary |
| Anything else | Built from source: a few minutes, needs a C compiler. If Rust is missing or older than 1.89, a temporary copy is fetched for the build |
| Windows | Not native. Run the command in a WSL terminal, or in Git Bash, which hands over to WSL. `kalipso-cli` then works in WSL terminals, not in PowerShell or cmd |

### Manual install

Download a build from [Releases](https://github.com/nexow-ai/kalipso/releases), unpack it, and put
`kalipso-cli` on your `PATH`.

### From source

```sh
git clone https://github.com/nexow-ai/kalipso && cd kalipso
cargo run --release -- path/to/project
```

Requires Rust 1.89 or newer.

## What else you need

Nothing else is needed to start. These make more of Kalipso work:

| Tool | For |
|---|---|
| [Claude Code](https://claude.com/claude-code) | The first tab, Ctrl+K in the editor, and the commit, pull request and review writers. The first tab offers its installer |
| Other coding agents | Their tabs. Each tab offers the agent's official installer: see [Coding agents](agents.md#installing-an-agent) |
| `git` | The Changes and History tabs, the gutter and the branch in the footer |
| [GitHub CLI](https://cli.github.com/) (`gh`), logged in | Opening pull requests |
| `curl` | Update checks and the footer's market quotes |
| A [language server](language-servers.md) | Go to definition and problems |
| A terminal with Nerd Font symbols | File icons: the Kalipso window, WezTerm or Ghostty |

## Updates

kalipso-cli checks for a new release when it starts and every hour after. When one is out, it asks
**Update and reopen?** once you've paused for 10 seconds with nothing unsaved, so the question can't
catch keys meant for the editor or Claude, and reopening can't lose work.

- **`y`** runs the installer in the background: `install.sh` if the Kalipso program is installed, as
  it updates kalipso-cli too, or else `install-cli.sh`. Esc while it runs keeps you working, and the
  update takes effect the next time you open Kalipso.
- **Then it reopens** in the same folder, with Claude carrying on with the conversation it had
  open. In the Kalipso window, `y` in any project tab closes all its tabs, and the new version's
  window opens them again, each project with its files and Terminal tabs. Elsewhere the new
  kalipso-cli opens in the same terminal.
- **`n`** dismisses it until the next hourly check. In the Kalipso window, each project tab asks,
  and your answer in one of them goes for all: the question goes away in the others too.

If the installer fails, the status line shows its last line, and the next check asks again. You can
always update by running an installer again. Versions before 0.6.0 don't check, so update those by
running an installer once. Claude's conversation carries over from 0.7.0 on.

## Uninstalling

| Program | Delete |
|---|---|
| Kalipso, Linux | `~/.local/lib/kalipso`, `~/.local/bin/kalipso`, `~/.local/share/applications/kalipso.desktop` |
| Kalipso, macOS | `~/Applications/Kalipso.app`, `~/.local/bin/kalipso` |
| Kalipso, Windows | `%LOCALAPPDATA%\Programs\Kalipso`, its Start menu entry and its `PATH` entry |
| kalipso-cli | `~/.local/bin/kalipso-cli` and the `PATH` line the installer added to your shell config |

kalipso-cli settings and sessions live in `~/.config/kalipso`; delete it too to forget them. Claude
Code keeps its own in `~/.claude`. See [Settings and files](configuration.md).
