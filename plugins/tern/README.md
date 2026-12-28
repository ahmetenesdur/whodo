# whodo for Tern

A cat in Tern's widget bar. It stays dark until an AI coding agent **outside** Tern needs you: in Paseo, in Terminal, iTerm2, Rex or
tmux, or on another machine. Tern itself already tells you about the agents in it, so the plugin leaves those out.

![Tern's widget bar with an amber cat and the words 2 need you, and a card that tells who, where and since when](../../docs/tern-dark.png)

## Install

You need [whodo](https://github.com/ahmetenesdur/whodo) 1.4.3 or later, on macOS or Linux:

```sh
brew install ahmetenesdur/tap/whodo
tern plugin install github.com/ahmetenesdur/whodo/plugins/tern
```

Then open the list of commands (⇧⌘P, on Linux Ctrl+Shift+F1), type `whodo` and choose **Add whodo to the widget bar**. ⌘J (on Linux
Ctrl+Alt+Shift+J) shows the bar if it is hidden.

## What it shows

| | |
|---|---|
| only the cat | nobody outside Tern needs you |
| **2 need you** | rest the pointer on it to see who, where and since when |
| 1 may need you | whodo cannot be sure; this happens with a Codex that runs without its app server |
| **?** | something cannot be seen now, such as a machine that is not reachable; the card names it |
| **whodo ?** | whodo is starting, missing, too old or has stopped; the card says which |

A click opens whodo in a tab, or goes to the one that is open.

## What it does

It runs `whodo --watch`, which looks every 5 to 15 seconds; on the author's M-series Mac that takes about 2 % of one processor core. It cannot
allow, stop or message an agent, and it sends no notices of its own. The titles of your sessions are shown in every Tern window
attached to this computer, also on your other devices; commands, questions and replies are not, and a session without a title goes by its project.

To show agents on other machines, add them to whodo: `whodo --add-machine me@server`.

## Update and remove

Update: `tern plugin install github.com/ahmetenesdur/whodo/plugins/tern --force`

Remove: `tern plugin remove whodo`
