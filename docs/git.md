# Git

The Explorer's **Changes** and **History** tabs are Kalipso's Source Control: what changed, every
branch as a graph, and the git actions you'd reach for in VS Code. Claude writes the commit messages
and pull requests; your own git makes them.

Alt+2 and Alt+3 in the Explorer go to Changes and History, as do Shift+←/→, Tab / Shift+Tab and a
click. The footer's **Git** popover has the same actions from anywhere, and its branch button shows
the branch, how many commits it is ahead of and behind its upstream (↑ ↓) and how many files have
changed.

You need `git`. Pull requests also need the [GitHub CLI](https://cli.github.com/) (`gh`), logged in,
and commit messages, pull requests and reviews need [Claude Code](https://claude.com/claude-code).

## Changes

Changes lists the changed files in sections, as VS Code does: merge conflicts (`!`), staged and
changed. A file with both staged and unstaged edits shows once, under changed. Each row shows the
file's name, its folder dimmed, the lines added and removed, and a status letter: `M` modified, `A`
added, `D` deleted, `R` renamed, `U` untracked. The first row counts the files, or the chosen ones,
with their total lines.

| Key | Action |
|---|---|
| Enter or click | Show the diff against HEAD, or open the file if it's new |
| `o` | Open the file |
| Space / `a` | Choose a file / all files, or none, for `c` and `r` |
| `c` | Commit, with messages Claude writes |
| `b` | Compare two branches |
| `P` | Open a pull request |
| `r` | Have Claude review the changes |
| `R` | Reload |

The tab reloads by itself as files change, and the editor's gutter marks the same changes line by
line.

## History

History shows the commits on every branch, remote branch and tag as a colored branch graph: each
branch keeps its own lane and color, `◉` marks HEAD, and names show as
`(HEAD -> main, origin/main, tag: v1)`. When the tab is tall enough, the selected commit's full hash,
author and email, date, parents and whole message show under the list. Reaching the bottom reads
older commits. Alt+Z gives the pane the whole window, which helps with a busy graph.

| Key | Action |
|---|---|
| Enter or click | Show the commit and its diff |
| `c` | Check out a branch on the commit, a remote one as a new local branch, or the commit on no branch |
| `b` | Make a branch at the commit and switch to it |
| `t` | Tag the commit |
| `p` | Cherry-pick the commit onto the current branch |
| `v` | Revert the commit: a new commit that undoes it |
| `x` | Reset the current branch to the commit: soft, mixed or hard (hard asks again) |
| `y` | Copy the commit's full hash |
| `/` / `n` | Find a commit by hash, name, message or author / the next one |
| `a` | Every branch, or only the current one |
| `r` | Have Claude review the commit |
| `R` | Reload |

History reloads by itself when any branch or tag moves: when you commit in a terminal tab, an agent
commits in its own worktree, or a fetch brings new commits.

Diffs and commits open in one read-only editor tab, which each new one replaces. Each tab's buttons
do the same as these keys, on one row: those that don't fit the pane's width wait behind the **…**
at its end.

## Commits and pull requests

`c` sends the diff of the chosen files (all of them if none are chosen) to Claude. Claude groups
them into [Conventional Commits](https://www.conventionalcommits.org/), one per feature, fix,
refactor and so on, with no `Co-Authored-By` lines or mentions of AI; Kalipso also removes any
such lines Claude adds. The commits open in the editor, and `y` makes them with your own git and
identity, hooks included. Each commit takes only its own files, so anything else you staged stays
staged.

`P` asks which branch to merge the current one into, or uses the compared branches, and Claude
writes a Conventional title and a body with Summary, Changes and Testing sections. After you check
it, `y` pushes the branch to `origin` and opens the pull request with `gh`. A compared branch that's
already a remote one, such as `origin/feature`, isn't pushed: the pull request opens from it.

`r` opens a Claude Code tab that reviews the chosen changes, a commit, or the compared branches, for
bugs, edge cases, security problems and improvements. It only reports; ask it to fix what it finds.

### What runs

Commit messages and pull requests come from `claude -p --model claude-sonnet-5-5`, with no tools,
no MCP servers, no hooks and only your user settings, not the project's, and no session saved.
For commits, Claude reads the list of chosen files and their diff, new files whole; for a pull
request, the branch's commits and its diff against the base. Either is cut at 150,000 characters
when it's longer. It uses your Claude plan like any other prompt.

The review is a full Claude Code tab, with your settings and permission rules, so it can read the
project and run tools as you allow.

## Comparing branches

`b` asks for a branch and then the one to compare it with, as a pull request between them would show
it: the commits only the first has, then the files it changed since they split. Choose
**Uncommitted changes**, or press Esc, to go back.

| Key | Action |
|---|---|
| Enter or click | Show the commit, or how the file changed |
| `p` | Cherry-pick the commit onto the current branch |
| `o` | Open the file |
| `g` | Take the file as it is on the compared branch, replacing yours |
| `P` / `r` | Pull request / review for these branches |
| `b` | Compare other branches |
| `R` | Read the comparison again |

This is how you bring in an agent's work from its own branch: see
[A team of agents](tutorials/03-agents.md).

## Safety

Each git action asks first. If a cherry-pick or a revert conflicts, the conflicted files show under
**Merge conflicts**, marked `!` (after Esc, if you were comparing branches): fix them, then run
`git cherry-pick --continue` or `git revert --continue`, or `--abort`, in a terminal tab.

What Kalipso reads by itself, for the tree, the gutter and these tabs, never runs a program that a
repository's own config names: no fsmonitor, filters, text conversions, diff drivers or signature
checks. Opening a cloned repository runs none of its code. The actions you ask for, such as a commit,
run your git as usual, hooks included.
