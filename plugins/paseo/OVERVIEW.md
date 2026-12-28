whodo shows the AI coding agents that run outside Paseo, and tells you when one of them needs you: Claude Code, Codex or omp in a terminal on this computer, or on a server you reach over SSH. Paseo already tells you about its own agents, so the plugin leaves those out.

A cat in the sidebar lights up with the number of agents that wait for you. Its screen lists them with their title, what kind of answer they want, where they run and since when. It also shows how many agents are at work in which terminal, and names a server that cannot be seen at the moment.

Paseo delivers the notifications: to the app you are using, or to your phone when you are away. By default you hear about an agent once it has waited for 30 seconds. In the settings you can choose another delay, leave the titles out, or turn notifications off.

The plugin only shows. You answer an agent in its own terminal.

## Setup

The plugin runs the [whodo](https://github.com/ahmetenesdur/whodo) command, version 1.4.3 or later, which has to be installed on the computer that runs Paseo, and Paseo 0.22.4 or later. whodo supports macOS and Linux. If it is missing, the plugin's screen shows how to install it; the plugin does not install it.

To see agents on your servers, add them to whodo once with `whodo --add-machine me@server`. From then on whodo connects to them over SSH while the plugin runs. It copies a small helper to `~/.cache/whodo` on the server and runs it there; the helper comes with whodo and is not downloaded.

If `enableTerminalAgentHooks` is on in Paseo, Paseo itself tells about Claude Code and Codex in its own terminals. The plugin then leaves those out as well.

## What it reads and sends

The plugin starts `whodo --watch` and reads what it prints: titles, project names, programs, places and times. Commands, questions and replies are not part of it. A session without a title goes by its project. whodo finds the sessions through the system's list of processes and the logs of these programs, and connects only to servers you added to it. The helper on a server sends it what your agents there do, over SSH. The plugin also reads `enableTerminalAgentHooks` in the settings of this Paseo.

Notifications carry the title of the session, unless you turn that off, and the place where it runs. They travel the way of all Paseo notifications: Paseo decides on which device they appear, everybody who has access to this Paseo may see them, and for a phone they go through push services on the internet. Only the owner of the daemon can see the list itself.

whodo looks every 5 to 15 seconds; on the author's M-series Mac that takes about 2 % of one processor core.
