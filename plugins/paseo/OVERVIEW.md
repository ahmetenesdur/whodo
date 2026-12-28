whodo shows your AI coding agents on one screen, on the computer and on the phone: those in Paseo, and Claude Code, Codex and omp in the terminals of this computer and of servers you reach over SSH. For each one it says in plain words what it is doing. It also shows what has finished, who needs you and what keeps the computer busy.

A row in the sidebar says what matters most, such as "1 needs you" or "3 finished", with up to six small windows, one for each agent that has not finished. The window of one that needs you is lit. The screen has everybody, in this order: who needs you, who may need you, what cannot be seen now, who may be stuck, what has finished, who is at work, and the load of each computer. An agent in Paseo opens with a tap, if the app is connected to the Paseo it runs in. An agent in a terminal you answer there; the plugin only shows it.

Whoever has finished stays under Finished until you open it from there or press Mark as seen. If it gets new work, it moves to those at work, and it goes when its session is closed. The list has the last 40 that finished, and says how many more there are. What you have seen is kept on each device separately, so it is still new on the computer when you marked it on the phone. A notification or a look at the sidebar marks nothing. When you use the plugin for the first time, the last 12 hours count as new.

For agents outside Paseo the plugin also notifies you when one needs you; Paseo already does that for its own. Paseo delivers the notification to the app you are using, or to your phone when you are away. By default you hear about an agent once it has waited for 30 seconds. In the settings you can choose another delay, leave the titles out, or turn notifications off.

## Setup

The plugin runs the [whodo](https://github.com/ahmetenesdur/whodo) command, version 1.5.0 or later, which has to be installed on the computer that runs Paseo, and Paseo 0.22.4 or later. whodo supports macOS and Linux. If it is missing or too old, the plugin's screen shows how to install or update it; the plugin does not do that itself.

To see agents on your servers, add them to whodo once with `whodo --add-machine me@server`. From then on whodo connects to them over SSH while the plugin runs. It copies a small helper to `~/.cache/whodo` on the server and runs it there; the helper comes with whodo and is not downloaded.

If `enableTerminalAgentHooks` is on in Paseo, Paseo itself notifies you about Claude Code and Codex in its own terminals. The plugin then sends no notifications about those. It still shows them.

## What it reads and sends

The plugin starts `whodo --watch` and reads what it prints about each agent: its title, project, program, place and state, what it does in a few fixed words such as "Running tests", how many steps of its own plan are done, since when it waits or when it finished, how much of the computer it uses, and its number in Paseo. For each computer it reads the total load and the names of the three programs or groups that use it most besides the agents, such as Xcode. Tasks, commands, questions and replies are not part of it. A session without a title goes by its project. whodo finds the sessions through the system's list of processes, the `paseo` command and the logs of these programs, and connects only to servers you added to it. The helper on a server sends it what your agents there do, over SSH. The plugin also reads `enableTerminalAgentHooks` in the settings of this Paseo.

Only the owner of the daemon can see the screen's list. Notifications carry the title of the session, unless you turn that off, and the place where it runs. They travel the way of all Paseo notifications: Paseo decides on which device they appear, everybody who has access to this Paseo may see them, and for a phone they go through push services on the internet.

whodo looks every 5 to 15 seconds; on the author's M-series Mac that takes about 3 % of one processor core.
