# Troubleshooting

Fixes for what most often goes wrong: keys a terminal keeps for itself, an agent or update that
doesn't come, and the Windows build. If yours isn't here, search the
[issues](https://github.com/nexow-ai/kalipso/issues) or open one.

## Alt keys don't reach kalipso-cli

Terminals can keep these shortcuts for themselves. Clicking a pane always works as a fallback.

### macOS

The Option key types special characters by default, so make it act as Alt.

- **Terminal:** Settings > Profiles > Keyboard > Use Option as Meta key.
- **iTerm2:** Settings > Profiles > Keys > General > Left Option key > Esc+.

### WezTerm

The [Kalipso desktop program](desktop.md) already passes these keys through. For your own WezTerm:
kalipso-cli sets a `KALIPSO` user variable while it runs, so a config can pass the keys through only
then. Wrap your existing bindings:

```lua
local act = wezterm.action

local function kalipso_or(key, fallback)
  return wezterm.action_callback(function(window, pane)
    if pane:get_user_vars().KALIPSO == '1' and pane:is_alt_screen_active() then
      window:perform_action(act.SendKey { key = key, mods = 'ALT' }, pane)
    else
      window:perform_action(fallback, pane)
    end
  end)
end

-- Do the same for the other arrows, and Alt+1-9 if you've bound them.
{ key = 'LeftArrow', mods = 'ALT', action = kalipso_or('LeftArrow', act.ActivatePaneDirection 'Left') },
```

This also works over SSH. It doesn't work through tmux, which swallows the variable.

### tmux

If your config binds Alt+arrows:

```tmux
bind -n M-Left  if -F '#{==:#{pane_current_command},kalipso-cli}' 'send-keys M-Left'  'select-pane -L'
bind -n M-Right if -F '#{==:#{pane_current_command},kalipso-cli}' 'send-keys M-Right' 'select-pane -R'
bind -n M-Up    if -F '#{==:#{pane_current_command},kalipso-cli}' 'send-keys M-Up'    'select-pane -U'
bind -n M-Down  if -F '#{==:#{pane_current_command},kalipso-cli}' 'send-keys M-Down'  'select-pane -D'
```

## Ctrl+P, Ctrl+B or Alt+F do nothing

In the Terminal pane they belong to the tab's program: Ctrl+P is Claude Code's, Ctrl+B runs its
command in the background. Move to the Explorer or the editor first (Alt+← or a click), or use
the footer's **Find** and **Search** buttons, which work from anywhere.

## Shift+Enter sends the message instead of a new line

Your terminal sends Shift+Enter as plain Enter. kalipso-cli tells them apart in the Kalipso window
and in terminals with the kitty keyboard protocol: kitty, foot, Ghostty, and WezTerm with
`enable_kitty_keyboard = true` in its config. Elsewhere, Ctrl+J or `\` then Enter add a line.

## Claude Code doesn't see the editor

`/ide` in a Claude tab should list Kalipso. If it doesn't:

- The tab must run inside kalipso-cli: Claude finds the editor through the environment each tab gets.
  A Claude started in another terminal doesn't.
- Claude Code and kalipso-cli must agree on Claude's folder. If you set `CLAUDE_CONFIG_DIR`, set it
  before starting kalipso-cli, so both use it. kalipso-cli writes its lock file in that folder's
  `ide`.

## Commit messages or a pull request don't come

`c`, `P` and Ctrl+K run `claude -p`, so Claude Code must be installed and logged in: run
`claude -p hello` in a terminal tab to see what it says. Pull requests also need the
[GitHub CLI](https://cli.github.com/) logged in (`gh auth status`) and an `origin` remote to push to.

## The App view says a tool is missing

- **Browser**: it runs Chrome, Chromium, Brave or Edge, as installed. `sudo apt install chromium`
  on Debian or Ubuntu, `brew install --cask chromium` on macOS.
- **Mobile**: install [Android Studio](https://developer.android.com/studio), and make an emulator
  in its Device Manager. If the SDK isn't in `~/Android/Sdk` or `~/Library/Android/sdk`, set
  `ANDROID_HOME` to it. A phone plugged in needs USB debugging on, and its prompt answered.
- **Desktop windows** on Linux: `sudo apt install xvfb xdotool ffmpeg`. Without them, programs still
  run in the tab, and their windows open on your desktop.

## Pictures look blocky

Pictures show real pixels in terminals that can draw them: the Kalipso window, WezTerm, kitty,
iTerm2 and those with sixel. Where kalipso-cli can't find a way to draw them, it uses half-height
blocks instead.

## Colors stay changed after kalipso-cli was killed

Themes set the terminal's own colors, and kalipso-cli puts them back when it quits. If it was killed
instead, put them back yourself, or open a new terminal:

```sh
printf '\033]104\007\033]110\007\033]111\007\033]112\007'
```

## Files can't go to the Trash

Some places have no Trash, such as network drives and WSL. Kalipso then asks before deleting the
files for good. Say no to keep them.

## Kalipso opens no window on Windows

It needs an OpenGL driver, which some virtual machines lack. The log in
`%USERPROFILE%\.local\share\wezterm` says why.

## kalipso-cli doesn't run on Windows

It only runs in WSL terminals (or Git Bash, which hands over to WSL), not in PowerShell or cmd.

## A tab says Claude Code isn't installed

kalipso-cli looks for `claude` on your `PATH`, then in `~/.local/bin`, then on your interactive
shell's `PATH` (for nvm and similar). Click **Install**, or type `y`, to run Anthropic's installer
there, or install [Claude Code](https://claude.com/claude-code) yourself and press Alt+T in the
pane, then 2.

The Changes tab's `c` and `P`, and the editor's Ctrl+K, look for `claude` only on your `PATH` and in
`~/.local/bin`, so a copy
installed through nvm needs to be on the `PATH` kalipso-cli starts with.

## No update is offered

kalipso-cli asks GitHub with `curl`, so it needs both, and it waits until you've paused for 10
seconds with nothing unsaved and no popover open. It doesn't check at all while the footer's version
popover has **Check for updates every hour** switched off, and after an `n` it asks again only at
the next hourly check. Versions before 0.6.0 never check: run an installer once. To see what
it would find:

```sh
curl -fsSLI -o /dev/null -w '%{url_effective}\n' https://github.com/nexow-ai/kalipso/releases/latest
```

## An update fails

The status line shows the installer's last line, and kalipso-cli asks again at the next hourly check.
To see the whole output, run the installer yourself (see [Installation](installation.md)).

## F12 or F8 does nothing

Install the language server for your language and answer the first-use prompt. See
[Language servers](language-servers.md).

## Selecting text copies only one pane

kalipso-cli captures the mouse. Hold Shift for your terminal's own selection.
