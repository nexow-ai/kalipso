# Make it yours

Themes, accents, pane sizes, language servers and the footer's settings. Five minutes, and Kalipso
remembers all of it: [Settings and files](../configuration.md) says where.

## Pick a theme

Click **Theme ▴** in the footer, or press F1 and type "theme".

```keys
↑, ↓  Try the themes: each one previews as you move
Enter  Keep it
Esc  Put back the one you had
```

There are twenty, five of them gradients, plus your terminal's own colors. They set the terminal's
colors, so Claude Code and your shells follow them, and the terminal gets its own colors back when you
quit. The Kalipso window draws a gradient behind the text; other terminals get its middle color. The
same popover picks an accent color for the focused pane and the selection.

This website has the same themes, gradients too, under **Theme ▴** in its footer.

## Shape the panes

```keys
Alt+Shift+←, Alt+Shift+→  Move the focused pane's border
Ctrl+B  Hide or show the Explorer, from any pane but the Terminal
Alt+Z  Zoom the focused pane, and back
```

Dragging a border with the mouse works too, and in the Kalipso window it's the way, as
Alt+Shift+arrows split the window there. **Layout ▴** in the footer hides or shows the Explorer and
Terminal panes and picks a layout: default, wide editor, wide terminal, or editor and terminal half
each, without the Explorer. Each layout ends a zoom and brings back the panes it uses. In the
Kalipso window it also sets the window's opacity, from 40% to 100% (70% by default). It also chooses
whether the Explorer shows dotfiles and ignored files, and whether the footer shows market quotes.

## Follow the markets

Click a quote in the footer, or press F1 and type "markets".

```keys
↑, ↓  Pick a quote, with its chart beside the list
←, →  Its change over the last hour, day, week and on to ten years. The footer's quotes follow
Tab, Shift+Tab  Only the stocks, bonds, options, FX, crypto, energy, metals or crops
Enter  Open its page on Yahoo Finance
```

Typing finds one by name, and the last row turns the quotes off. See
[Market quotes](../cli.md#market-quotes).

## Turn on a language server

Kalipso uses rust-analyzer, pyright or pylsp, typescript-language-server, gopls and clangd when they
are installed.

```keys
F12  Go to definition. The first time in a project it asks to start the server
y  Say yes, saved for that project
F12  Again once the server is up: while it indexes, the footer says it's still working
Shift+F12  Come back
F8  Next problem
```

Language servers run code from the project, such as build scripts, which is why each project asks
first. See [Language servers](../language-servers.md).

## Choose Claude's model and effort

**Claude ▴** in the footer sets the model and effort new Claude tabs start with: Opus 5.5 at xhigh
until you pick others. Inside a tab, Claude Code's own `/model` and `/effort` change that session.

## Updates

New releases ask before they install, once you've paused with nothing unsaved, then reopen in the same
folder with Claude's conversation intact. The version button at the right end of the footer turns
the hourly check off. See [Updates](../installation.md#updates).

Next: [Ask in the editor](05-ask-in-the-editor.md).
