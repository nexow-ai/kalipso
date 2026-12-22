# Commits that write themselves

Review what changed, let Claude group it into Conventional Commits, and open a pull request, without
leaving Kalipso. About ten minutes.

You need a git repository with a few uncommitted changes. Pull requests also need the
[GitHub CLI](https://cli.github.com/) (`gh`), logged in.

## See what changed

```keys
Alt+←, Alt+→  Walk the tabs to the Explorer, or click it
Alt+2  Show its Changes tab
↑, ↓  Move through the changed files
Enter  Show a file's diff against HEAD
```

The diff opens in the editor: click **Changes** to come back. Changes lists merge conflicts, staged
files and the rest, like VS Code's Source Control. Each row has the file's name, its folder, the
lines added and removed, and a status letter: `M` modified, `A` added, `D` deleted, `R` renamed, `U`
untracked. The first row counts them all.

## Choose what goes in

```keys
Space  Choose a file, or unchoose it
a  Choose all files, or none
```

With nothing chosen, the next steps take every changed file.

## Ask for a review first

```keys
r  Open a Claude Code tab that reviews the chosen changes
```

It looks for bugs, edge cases, security problems and improvements, and only reports. Ask it to fix
what it finds, or read on and commit. The review takes the focus: click **Changes** to come back.

## Let Claude write the commits

```keys
c  Send the chosen diff to Claude
y  Make the commits it wrote, once you've read them
```

Claude groups the changes into [Conventional Commits](https://www.conventionalcommits.org/), one per
feature, fix or refactor, with no `Co-Authored-By` lines or mentions of AI. They open in the editor
first. `y` commits them with your own git, identity and hooks, each with only its own files, so
anything else you staged stays staged. Click **Changes** to come back from the editor.

## Open a pull request

From a branch, such as `feat/hours` in the video:

```keys
P  Pick the branch to merge into
y  Push the branch and open the pull request. n waits
```

Claude writes a Conventional title and a body with Summary, Changes and Testing sections, in the
editor. Check it, then `y` pushes to `origin` and opens the pull request with `gh`. Click **Changes**
to come back.

## Look back

```keys
Shift+→  Switch to the History tab
Alt+Z  Zoom it, to see the whole graph. Alt+Z again comes back
Enter  Show a commit and its diff
/  Find a commit by hash, name, message or author
```

History draws every branch, remote branch and tag as a colored graph, with `◉` on HEAD. From there,
`t` tags a commit, `p` cherry-picks it, `v` reverts it and `b` starts a branch at it. `t` and `b`
ask for a name, and `p` and `v` ask first. Every key is in [Git](../git.md).

Next: [A team of agents](03-agents.md).
