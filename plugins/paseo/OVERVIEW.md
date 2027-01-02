A light in Paseo's sidebar goes on when one of your AI coding agents needs you: those in Paseo, and also Claude Code, Codex, OpenCode and omp in any terminal on this computer and on servers you reach over SSH. One press opens [whodo](https://github.com/ahmetenesdur/whodo), a program for the terminal that shows on one screen what each of them is doing.

## The light

| The window | The words | |
| --- | --- | --- |
| Lit, with a cat in it | "1 needs you" | An agent asks for permission, waits for your answer, or failed and stopped |
| Two eyes in the dark | None, "3 finished" or "1 left unfinished" | Nobody needs you. Both mean since you last looked at whodo, in Paseo or anywhere else. Left unfinished: an agent has stopped with something left on its own to-do list (with whodo 1.13 or later) |
| Dark | "1 may need you", "1 may be stuck", "cannot see everyone" | An agent ended with a question that you have not read (with whodo 1.12 or later), whodo is not sure, or it cannot reach a server |

Beside the words are up to six small windows, one for each agent that is at work, waits or needs you.

## One press

whodo opens in a place of its own that is not in your list of workspaces, and stays there until you quit it. At the top is who needs you and what for. You can message and stop agents in Paseo there, deny what they ask for, and allow shell commands of Claude Code and omp. With whodo 1.11 or later you can also message, stop, allow and deny OpenCode 2 in a terminal. Any other agent in a terminal you answer in that terminal. On a computer a second press on the row, or q in whodo, takes you back to where you were. On a phone the arrows turn the pages, Tab goes to the next button and Enter presses it. "Open whodo" is also in the Command Center, and you can give it keys in Settings › Shortcuts.

## When you are away

For agents outside Paseo the plugin sends a notification, on your phone too, when one has waited for you for 30 seconds. A press on it opens whodo. Paseo does the same for its own agents already. In the settings you can choose another delay, leave the title of the session out, or turn the notifications off. The plugin does not notify you when an agent finishes.

If `enableTerminalAgentHooks` is on in Paseo, Paseo itself notifies you about Claude Code and Codex in its own terminals. The plugin then leaves those to it.

## Setup

The plugin needs the whodo command, version 1.6.0 or later, on the computer that runs Paseo (macOS or Linux), and Paseo 0.22.4 or later.

If whodo is missing or too old, a press on the row opens a terminal that shows the command for it: `brew install ahmetenesdur/tap/whodo` or, without Homebrew, a download from the [releases of whodo](https://github.com/ahmetenesdur/whodo/releases). It runs only if you press Enter there or answer y or yes. After any other answer, or if you close the tab before, nothing is installed. An older whodo is updated in the same way.

To see agents on your servers, add them once with `whodo --add-machine me@server`. From then on whodo connects to them over SSH while the plugin runs. It copies a small helper to the server, to `~/.local/share/whodo` (up to whodo 1.14 to `~/.cache/whodo`), and runs it there; the helper comes with whodo and is not downloaded.

## What it reads and sends

The plugin starts `whodo --watch` and reads what it prints about each agent: its title, project, program, place and state, and since when it waits. Commands, questions and replies are not part of that. whodo finds the sessions through the system's list of processes, the `paseo` and `claude` commands, the logs of these programs, and the servers that Codex and OpenCode run on the computer. To other computers it connects only if you added them.

- **The row** gets numbers only, no names. Only the owner of the daemon gets them.
- **A notification** has the name of the program, the title of the session, unless you turn that off, and where it runs. It travels the way of all Paseo notifications: Paseo decides on which device it appears, and for a phone it goes through push services on the internet. On a Paseo that you share, everybody who may see all of it can get them.
- **whodo itself** shows more: tasks, commands and replies. Only the owner can open it with the plugin, but it runs in an ordinary terminal of Paseo. People you share this Paseo with can look at that terminal too, as at all the others, or start whodo in one of their own.

The plugin cannot allow, stop or message an agent. whodo can do that for agents in Paseo and for OpenCode, once you have confirmed what is on the screen.

whodo is open source, in the same repository as this plugin. GitHub builds its releases and signs a record of that, which `gh attestation verify` checks.

whodo looks every 5 to 15 seconds; on the author's M-series Mac that takes up to 3 % of one processor core, and about as much again while its screen is open.
