# Agents that carry on

Crashes happen. The machine reboots for an update, the battery dies, the system runs out of memory
and ends the window, or Kalipso updates itself. With agents at work in five projects, that used
to mean five conversations to find, reopen and nudge by hand. Kalipso does it for you: one question
when it opens again, and every agent that was interrupted goes back to work. About five minutes.

## Put two agents to work

Open two projects in the Kalipso window, each with a Claude Code tab, and give each one a task that
takes a while:

```keys
Ctrl+Shift+T  A new project tab: pick a second project on its welcome
Alt+T  In each project, a Claude Code tab
"Write tests for every public function in src/"  A task long enough to still be running in a minute
```

While they work, their Terminal tabs show **●**, and so does each project's tab at the top of the
window. Kalipso saves which agents are at work as it goes, not only when it closes.

## Pull the plug

Now close the window the hard way, as a crash would:

```keys
Ctrl+Q  Quit Kalipso: all its tabs. Or the window's close button, or a reboot
```

Nothing asks you to wait, and nothing needs saving. The agents stop mid-sentence.

## Open it again

Start Kalipso from your applications menu. Every project comes back in its tab, each with its files
and Terminal tabs, and each Claude Code tab back in its own conversation. Then Kalipso asks:

```text
2 agents were interrupted in api and web. Tell them to continue?
```

```keys
y  Each agent gets "continue" typed into it once it has started, and picks up where it stopped
```

The **●** marks come back, tab by tab. Answer in any project's tab: the others put the same question
away and do as you said. **n** or **Esc** leaves every agent at its prompt, history and all, for you
to pick up yourself.

## After an update

An update closes the window with all its tabs and opens them again in the new version, so it asks
the same question. Say yes to the update while your agents work, and they keep going in the new
version.

Only agents that were at work are asked about. One waiting on you (**?**) or done (**✓**) wasn't
interrupted. See [When Kalipso closes mid-task](../agents.md#when-kalipso-closes-mid-task) for every
detail.

That's the tour. **F1** lists every command, with its keys, whenever you forget one.
