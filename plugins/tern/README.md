# whodo for Tern

The cat in the widget bar lights up when one of your AI coding agents outside Tern needs you. Rest the pointer on it to see who it is, what the others are
doing and who has finished, without leaving the tab you work in.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="../../docs/tern-light.png">
  <img src="../../docs/tern-dark.png" alt="Tern's widget bar with an amber cat and the words 1 needs you. The card above it shows seven small windows, one with a cat in the light, and below them: Release notes for 2.4, Claude Code in Paseo asks for permission, 1 min; Tax rules for 2027, Claude Code in Paseo ended with a question, 4 min; Faster start of the app stopped 35 min ago, 1 left to do; two agents working, each with what it does; and more: 1 finished, 1 working.">
</picture>

Tern tells you about the agents in its own tabs. This plugin adds the others to its widget bar: in Paseo, Terminal, iTerm2, Rex or
tmux, and on your servers.

## Install

You need [whodo](https://github.com/ahmetenesdur/whodo) 1.6 or later, on macOS or Linux. This page describes 1.15; older versions tell less.

```sh
brew install ahmetenesdur/tap/whodo
tern plugin install github.com/ahmetenesdur/whodo/plugins/tern
```

Then open the list of commands (⇧⌘P, on Linux Ctrl+Shift+F1), type `whodo` and choose **Add whodo to the widget bar**. ⌘J (on Linux
Ctrl+Alt+Shift+J) shows the bar if it is hidden.

## What it shows

Next to the cat is the first of these that is true:

| | |
|---|---|
| **2 need you** | they ask for permission, wait for your answer or stopped with an error; only this is amber |
| 1 may need you | it ended with a question that you have not read, it may be stuck, or whodo cannot be sure, as with a Codex that runs without its app server |
| 1 left unfinished | it has stopped with something left on its own to-do list since you last looked at whodo |
| 2 finished | since you last looked at whodo, in Tern or anywhere else |
| 3 working | |
| only the cat | no agent is working outside Tern |

A **?** after it means that something cannot be seen now, such as a server that is not reachable; the card names it. **whodo ?** means
that whodo is starting, missing, too old or has stopped; the card says which.

Rest the pointer on the cat to see the card:

- up to 14 small windows, one for each agent, with a cat in the light where somebody needs you
- who needs you, for what, where and since when; **Open** goes to the agent if it is in Paseo
- who finished since you last looked at whodo, or stopped with something left to do; **Seen** clears them here
- what the others are doing
- what keeps this computer busy, once it is at least half busy: up to three programs, or agents with the jobs they started, that use 10 % or
  more, also those in Tern

The card names up to five agents, those who need you first, and counts the rest; what keeps the computer busy comes after them. A click on the cat opens whodo in
a tab, or goes to the one that is open. That clears the finished ones and the questions too.

To see agents on your servers, add them to whodo: `whodo --add-machine me@server`.

## What it reads and what it costs

What it knows about agents comes from `whodo --watch`. It also reads the titles of Tern's panes, to find an open whodo, and its own settings. whodo looks every 5 to 15 seconds; on the author's M-series Mac that takes about 3 % of
one processor core.

It cannot allow, stop or message an agent, and it sends no notices of its own. It stores which finished agents you marked as seen, by their
ids and times, and forgets those older than 30 days the next time you do, unless they are still news.

The titles of your sessions, what each agent does in a few plain words ("Running tests") and the names of busy programs are shown in
every Tern window attached to this computer, also on your other devices. Commands, questions and replies are not, and a session
without a title goes by its project.

## Update and remove

Update: `tern plugin install github.com/ahmetenesdur/whodo/plugins/tern --force`

Remove: `tern plugin remove whodo`
