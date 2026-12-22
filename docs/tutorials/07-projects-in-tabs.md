# Several projects in one window

The Kalipso window holds one project in each of its tabs, each with its own kalipso-cli, files and
coding agents. Open a second and a third project, then move between them with AltGr. About five
minutes.

## Open another project

Start in a project, then:

```keys
Ctrl+Shift+T  A new project tab: it opens on the welcome
"harbor"  Type to find the project in the welcome's list
Enter  Open it
```

The new project starts like any other, with its own Explorer, editor and Claude Code. The tab bar
shows up at the top, with each project and its number: `1: tides`, `2: harbor`. The tab bar's **+**,
and **New project tab** in the footer's **Project ▴** popover, open a new project tab too.

## Switch with AltGr

AltGr is the Alt key to the right of the space bar. Here you don't hold it down: **tap it**, which is
press it and let it go, **then** press the arrow.

```keys
AltGr, ←  Tap AltGr, then ←: the previous project, tides
AltGr, →  Tap AltGr again, then →: the next one, harbor
```

Each tap readies one switch for a second and a half, so tap AltGr again before each one. Held down,
AltGr does what it always did: on a Spanish keyboard AltGr+2 still types `@`, and AltGr+1 `|`.

## Go straight to a tab by its number

Open a third project, then jump by the numbers on the tabs:

```keys
Ctrl+Shift+T  Another project tab
"lighthouse"  Find the third project
Enter  Open it: it's tab 3
AltGr, 1  Tap AltGr, then 1: tab 1, tides
AltGr, 3  Tap AltGr, then 3: tab 3, lighthouse
AltGr, 2  Tap AltGr, then 2: tab 2, harbor
```

Any number from 1 to 9 picks that tab.

## Without AltGr

AltGr works on Linux, with a keyboard layout that has it: Spanish, German, French, UK and most others
outside the US. On a US keyboard Right Alt is a plain Alt, and these do the same anywhere:

```keys
Ctrl+Tab  The next project tab
Ctrl+Shift+Tab  The previous one
Ctrl+Shift+1  Tab 1, on a US keyboard. Up to Ctrl+Shift+8, and Ctrl+Shift+9 is the last
```

A click on a tab in the tab bar works too, and dragging a tab onto another puts it there.

## Close a project

```keys
AltGr, 3  Back to lighthouse
Ctrl+Q  Quit: with other project tabs open, it asks what to quit
Enter  This tab, the first row. The second quits them all, to reopen next time
y  Yes: it asks first while the Terminal pane has tabs. Its tab closes, and the other projects stay
```

Each project keeps its own session. Open it again from the welcome, where your recent projects are at
the top, and its files and tabs come back as you left them. More in
[Several projects in one window](../desktop.md#several-projects-in-one-window).

Next: [Tab menus](08-tab-menus.md), to reopen, duplicate and rename tabs with a right-click.
