# More about whodo

The [README](../README.md) tells you what whodo is for and how to install it. This is the rest.

[Windows and terminals](#windows-and-terminals) · [What whodo knows](#what-whodo-knows) · [Left unfinished](#left-unfinished) · [Docker](#docker) · [Before you go](#before-you-go) · [The overview](#the-overview) · [Servers](#servers) · [Phone](#phone) · [In tmux](#in-tmux) · [Without the screen](#without-the-screen) · [Scripts](#scripts) · [Settings](#settings)

## Windows and terminals

The first line says who needs you. At the bottom are the windows of your agents, as many as fit. The one that needs you is lit, with a cat in it.
Where one may need you the light is faint: the cat sits there and wonders, or a `?` stands there if the cat is already in another window. When all is dark, you see only the
cat's eyes: in the window of an agent that may be stuck, keeps failing or still waits for your answer, or in any other. They are narrow while whodo cannot
see everyone, as when a server is not reachable; the windows of the agents there have their blinds down. Each agent keeps its place in the row. The window of the one that you have selected has a turquoise roof.

A ball of yarn lies in the window of an agent that has [left something unfinished](#left-unfinished). When nobody needs you, the cat's eyes are beside the yarn
of whoever stopped last.

The cat is called Nochka, Russian for "little night". She blinks at you when you come back after a while and all is well, and when your answer has put out the last light. `c` changes
her name, in up to 16 columns: `Ctrl+U` empties the line, `Enter` keeps what is there, and an empty line leaves her without a name.

With at least 140 columns and 20 lines, the details of the selected agent are beside the list. The list itself needs 76 columns by 10 lines, or 32 by 12.
A smaller pane, down to 20 columns by 4 lines, shows who needs you and what for, and the windows where they fit, for a corner of your screen. No key works
there but `q`. In a window below 76 columns or 18 lines you can also tap or click; in a larger one the mouse is left to your terminal, so that you can select
text with it. To select text in a small one, hold `Shift` while you drag; in iTerm2 that is `Option`, and in Terminal `Fn`.

While you write a message, a search or a name, the keys are those of a shell: the arrows, `Home` and `End` or `Ctrl+A` and `Ctrl+E` move the cursor, `Ctrl+W`
deletes the word before it, `Ctrl+U` and `Ctrl+K` everything before or behind it. `Esc` keeps a message that you have begun for later, until you quit whodo or
send it. `Ctrl+Z` takes you back to your shell for a while, and `fg` back to whodo.

`p` tries to go to the tab in tmux, Terminal, iTerm2, [Rex](https://superlogical.com/rex) and [Tern](https://stencil.so/tern). On a Mac it brings other
terminal apps to the front. If you run whodo itself over SSH, `p` works inside tmux, and in Rex with Remote Control on.

In Rex and Tern, whodo's own tab is marked when any agent on its list needs you, also one in Paseo or on a server. whodo reports it with
the [Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status), which any terminal may support. The title of the tab says how
many need you, in every terminal. While nobody does, but whodo cannot see everyone, it has a `?`.

whodo is in English or Turkish. It follows your system until you press `l`, and `WHODO_LANG=en` or `tr` counts more than both. Its colors follow the
background of your terminal, dark or light, if the terminal tells it. `NO_COLOR=1` turns them off.

`s` sorts the list: by project and name, by load, by cost or, with several computers, by machine. Loads change all the time, so the rows follow them only about
twice a minute, and never while you move among them. An agent's load is green as long as its computer has enough left. On a busy one it turns amber from 8% of
the whole processor and red from 20%: there it tells you who makes it slow.

## What whodo knows

- **Claude Code and Codex** tell whodo themselves what they are doing. Codex does so through its app server. If it runs without one,
  whodo reads its log. When the log does not tell whether Codex waits for you, it appears under *May need you*, with a faint light.
  Several sessions of Codex can share one app server; then whodo cannot tell which of them causes its load.
- **Codex in the ChatGPT app** has a server of its own that nobody else can ask, so whodo reads the logs of the chats that are open there.
  With several chats in one folder it may not be able to tell whose command runs; then it says so. Apps and editors that start Codex the
  same way should show up too, but only the ChatGPT app has been tried.
- **OpenCode 2** has one server in the background for all its windows, and whodo asks that one. The list has every session at work, with a window or without,
  and every one with a tab in a window that is open. One that has finished stays for three days if you have not looked at it in OpenCode yet, and it has a tab or
  OpenCode's app is open. A window without tabs, like that of `opencode mini`, does not tell which session it shows: whodo takes the one that it was opened
  with, or the latest one in its folder since then. Subagents belong to the session that started them. With several sessions whodo cannot tell which of them
  causes the load of the server, only that of their commands.
- **An OpenCode that does not tell its state** is version 1, which has no such server, or a window started with `--standalone` or `--server`, which uses
  another one, as does `opencode run` while no window has started the usual one. OpenCode's own app should show up too, but whodo has not been tried with it
  yet, nor with OpenCode's experiment of working on other computers.
- **Claude Code in the Claude app** is told by Claude Code itself, like one in a terminal. Without the `claude` command, whodo reads its notes.
- **An agent in Paseo that has finished** is closed by Paseo once it has done nothing for an hour. If you have not looked at it in Paseo yet, it stays on
  the list for three days, with its result, its question or its error, and a message starts it again. What another agent started is left to that one.
  An agent that only watches its pull request counts as done, and one that you go on with in a terminal is shown there.
- **A light also goes on** when an agent stopped because a usage limit is reached, credit is missing or a login failed, when a session of omp or Codex was
  opened again after its program had ended in the middle of the work, and for what a subagent asks. A plan that omp shows you, and a tool that a Codex without
  a server may have to ask for, appear with a `?`: their logs do not tell for sure.
- **An agent that ends in the middle of its work,** because it was killed, crashed or its window was closed, is on no list any more. whodo names it, in the
  first line if nobody needs you, until you press a key. It does the same when Paseo is closed while its agents are at work, and for whoever
  ended on another computer while that was out of reach. An omp that you leave with `/exit` is no such end. An OpenCode goes on in its server, and so does a
  Codex that has one; a chat in an app ends with the app.
- **A question at the end,** as in *Shall I push it?*, puts a `?` in the agent's window, and the list shows the question under *May need you*. The
  light is only faint, because the agent has finished. whodo finds the question by its question mark: in the last lines of the reply, before the choices that
  it ends with, or anywhere in it if the words turn to you, in English or Turkish. The `?` goes when you answer, when you have opened the question in the
  overview (`o`), in the agent's details (`Enter`) or in Paseo, when `p` has brought you to its terminal, or after an hour, not counting the time you were
  away. It also goes when you come back to it in OpenCode, if the terminal tells OpenCode that it is in front; tmux does so with `focus-events on`. If you
  have read it but not answered, `w` still says so for that hour, and so does the first line while nobody else needs you. An agent may go on by itself in between, because a job has ended or omp
  reminds it of its list: then the question is still open, for nobody has answered it. What an agent in Paseo tells the agent that started it is not counted.
- **omp goes on by itself** when a job ends that it waits for, such as a long build. Until then whodo says *Waiting for its background job*. A server that it
  has started is no such job: then omp is done, even where Paseo says that it waits.
- **Claude Code goes on by itself, too,** when a command ends that it has left in the background. Nobody can tell whether it waits for that one, as for tests,
  or not, as for a server. So whodo says what its own window says: in a terminal that it is done, in Paseo that it waits for a job. If it has left a subagent
  at work, it waits for that one. What it has asked you is shown in every case.
- **"Stopped, no jobs running"** means that Paseo still lists the agent as running, while its log says that its turn is over and nothing that it has started
  is at work. After five minutes it counts as one that may be stuck, as does one whose model has said nothing for ten minutes.
- **Which program an agent is** stands in its details (`Enter`) with the name. Agents that are marked as background in Paseo, or whose
  workspace is, are left out of its own list and of this one; `paseo ls --background` names them.
- **Allowing and denying** in Paseo need only the `paseo` command, not the plugin. When you allow a command of Claude Code, whodo tells Paseo to run exactly
  what you saw: a hook may have changed it on the way, and that change is then left out. [What can be allowed](../README.md#what-works-with-what)
- **In OpenCode** a yes counts once; to allow something for good, set a rule in OpenCode. A no also denies whatever else the same reply of the agent asks
  for, as it does in OpenCode itself. If you let it work outside its folder, an edit there may follow without another question; whodo shows it to you before.
  If you use a plugin that changes commands, or where they run, decide in OpenCode: its server does not always tell what was changed.
- **Stopping** an agent of OpenCode also stops its subagents, its scripts, and a picture or video that is being made for it, which its provider may still
  charge for. A command that it has left running in the background goes on.
- **Questions** with several options are answered in the Paseo app or in the terminal.
- **Costs** are known for omp, for OpenCode if it knows a price, and for other agents if Paseo or their log tells them; the total of the day counts omp only. They are
  estimates at API prices; subscriptions are billed differently.
- **omp** keeps its sessions in `~/.omp`, or where `omp config init-xdg` or `PI_CODING_AGENT_DIR` puts them; whodo looks there too, if that variable is also
  set where you start whodo.
- **A second account** of Claude Code or Codex with a folder of its own (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`) is found where it runs, and in Paseo if its
  settings name that folder.
- **Usage limits** come from omp, for the accounts you set up in it. Without omp, whodo shows what Codex wrote down last. `Claude ×2` below the agents is
  the average of two accounts; the overview (`o`) has each of them.

![An agent in Paseo asks to run git push origin release/2.4, and its window is lit. After y its light is out, and the cat sits in another window, wondering: that agent has a question](permission.png)

## Left unfinished

Some agents keep a to-do list while they work; the table below says which. When one stops before everything on it is done, a ball of yarn lies in its window,
and it stands under *Left unfinished* with what is left. Its details (`Enter`) list the first twelve steps. It asks you nothing, but usually goes on only after
a message. That one is there already: after `m` you read *Go on with what is left*, with the steps, and `Enter` and `y` send it. Whatever you type takes its
place, and in a terminal you have to write it yourself. If it says `2 left, a job is still running`, the end of that job may start it again. If it has ended
with a question, you see the question instead.

The yarn is news, and goes once you know: when you have opened the agent's details or the overview (`o`), when `p` has brought you to its terminal, when you
have looked at it in Paseo or OpenCode, or after an hour, not counting the time you were away. For that hour it stays in the list, with what is left, and `w`
names it too. After three days it is no news in any case.

There is no yarn

- if you have stopped the agent yourself;
- if it has done nothing about its list since you wrote to it last;
- if the same things are left as when you looked, and you have not written to it since;
- for what subagents leave, and agents that belong to another one in Paseo, because that one sees it;
- if the agent has set itself a reminder in Paseo, for then it goes on by itself;
- for a list that several sessions of Claude Code share (`CLAUDE_CODE_TASK_LIST_ID`).

whodo takes the list as it is: an agent that has forgotten to tick something off has yarn too, and one without a list has none, whatever it has left out.
To clear up a list, type `/todo done` or `/todo drop` in omp; ask the others to do it.

| | Does it keep a to-do list? |
|---|---|
| omp | yes, for larger tasks |
| Claude Code | with Haiku 4.5, Sonnet 4.6, Opus 4.7 and older models, and in its background sessions; with the others if `CLAUDE_CODE_ENABLE_TODO_TOOLS` is `1`, where you start it or under `env` in its `settings.json` |
| Codex | if its `config.toml` says `tools.update_plan.enabled = true` |
| OpenCode 2 | if its `opencode.json` says `"experimental": { "todo": true }` |

## Docker

Containers can go on when the agent that started them is done, or when its command was cut off. Select Docker's row below the agents and press `Enter` to
see all that run, under the names of the agents that use them; among those of one agent, whatever is unhealthy, keeps restarting or needs much of your
computer comes first. An agent's own details show what runs for it. whodo works out which agents may be using a container

- from the commands: who started it with `docker run`, or talks to it now, as with `docker exec` or `docker logs`; what the subagents of omp and Claude Code
  start counts for their agent;
- from the folder: whoever works in the project that Compose or a dev container was started in uses it;
- from the files: a container that uses files of a project counts for whoever works there, if nothing else tells more.

If it may be one of several agents, all of them are named. Those with *no known agent* may be yours, or left by an agent that is gone. What a script or a
test starts in the background may be listed there too, as may one without a name of its own that was started before whodo.

whodo only looks: it starts and stops no container, and never Docker itself. It asks an engine on the same computer, over its socket: the one in `DOCKER_HOST`
if that is set where you start whodo, or else the one that your `docker` command uses. On a server, its helper does so there. On Linux your user has to be
allowed to use Docker without `sudo`. Docker Desktop stops its virtual machine while no container runs, and whodo lets it sleep.

It was tried with Docker Desktop on a Mac and with Docker Engine on Linux. OrbStack, Colima and Rancher Desktop answer the same questions, but whodo has not
been tried with them yet.

## Before you go

Press `w` before you leave your computer. At the top is the answer. Below it is what happens to your agents if you walk away, close the lid of a
laptop, quit the apps that they run in or restart the computer, and, for agents that you started over SSH, if that connection ends.

![You can go. Leave the lid open. All 10 agents at work keep working, and one more has stopped with a step left. No agent waits for you, none is set to ask for permissions, caffeinate keeps this Mac awake, and no usage limit is near. With the lid closed all 10 pause. If you quit Paseo and Terminal, 9 will stop and 1 will keep working. If you restart this Mac, all 10 stop, and one of them works in /tmp, which a restart empties](leaving.png)

| | Does it keep a Mac awake while it works? | Does it stop when you close its window? |
|---|---|---|
| omp in a terminal | yes, also while it waits for you | yes |
| Claude Code in a terminal | yes, but [with a gap every four minutes](https://github.com/anthropics/claude-code/issues/81832) in which the Mac can fall asleep once its display is off, and only until half a minute after it is done or begins to wait for you | yes |
| Codex in a terminal | no | no, it finishes in its own server; with `--no-daemon` it stops |
| OpenCode in a terminal | no | no, it finishes in its own server |
| Agents in Paseo | only omp | no, but when you quit Paseo they do |

That is how Claude Code 2.1, Codex 0.180, OpenCode 2.7, omp 19.9 and Paseo 0.23 behave with their default settings; [a test with the real programs](../tests/live/run.py)
checks every week who keeps a Mac awake at work, and who stops with a window. To see what keeps the computer awake now, whodo does not rely on the table but asks
the system; only the gap is something it knows about Claude Code.

- **Permissions:** whodo looks at how each agent is set. Claude Code may stop to ask you in *default*, *accept edits* and *plan*, Codex if you are its reviewer.
  By itself omp asks for hardly anything, except in an editor, and OpenCode only before it reads a `.env` file; their settings, or the way you started omp,
  can change that. Where a model decides instead of you, as in the *auto* mode of Claude Code, whodo expects the agent to go on, although it can still turn to
  you now and then. An agent whose setting is not known is listed with a `?`.
- **Sleep:** agents on a computer that sleeps pause until it wakes up, and one that was in the middle of a reply may end with an error then. If nothing
  keeps your Mac awake, `caffeinate -i` in a terminal does, for as long as it runs. Locking the screen stops nobody; what counts is whether the computer sleeps.
- **The lid:** a laptop normally sleeps when you close it, also with `caffeinate`. A Mac stays awake if a display and power are connected.
- **SSH:** an agent that you started in an SSH connection ends with it, and the connection may end when the computer you connect from goes to sleep. In tmux it goes
  on, and so do Codex and OpenCode in their own servers.
- **Quitting an app:** in tmux, screen or zellij, and in the terminals of Rex and Tern, agents go on without a window. When you quit Paseo, it stops the
  agents it runs, unless *Keep daemon running after quit* is on in its settings or you have started its daemon yourself. If whodo does not know the app
  around an agent, it says so.
- **A restart** stops every agent on that computer. You can open the sessions again: `claude --resume`, `codex resume`, `omp --restore`. OpenCode goes on by
  itself once you open it again. Agents in Paseo go on when you send them a message, or by themselves if `agents.resumeOnStartup` is `true` in
  `~/.paseo/config.json`. A Mac also empties `/tmp`, as many Linux systems do: whodo names the agents that were started there, and those whose commands and
  edits are about a Git repository there.
- **Usage limits:** whodo warns you from 80% of a five-hour limit and 95% of a weekly one; if only omp uses it, the average of your accounts counts, for omp
  goes on with another one as long as one has room. whodo knows the limits from omp, or else what Codex wrote down last; otherwise it says that they are not known.
- **On Linux** whodo asks systemd, and in a session of GNOME also its power settings. Where another desktop or the computer around a container decides,
  whodo says that it cannot tell.
- **What it cannot know:** whether an agent ends with a question or gives up, whether a program crashes, an update restarts the computer or the
  network fails.

## The overview

Press `o` for what happened since you last looked, if you were away for more than ten minutes, or else in the last hour. Whoever needs you, or
ended with a question, comes first. *Left unfinished* names those that stopped [before their to-do list was done](#left-unfinished), with what is left.
*Finished* names the agents that have finished in that time and still are: one that got new work is at work again, one with a question that you have not
read stands above, and one that you have closed is gone. With omp you also see what its sessions cost today, and your usage limits.

![The overview: who needs you, who may need you, who may be stuck, what was left unfinished, what has finished, the cost of each hour, and the limits of each account](overview.png)

## Servers

```sh
whodo --add-machine me@server.example.com
```

![Agents from three computers in one list, each with the name of its machine. In the street below, each computer has its own houses with its name: in the first a light is on, with a cat in it, and the blinds of a fourth, which cannot be reached, are down. On the right is how busy each of them is, its memory and its disk, and when the fourth was seen last](machines.png)

- **Use the name or address you type after `ssh`.** Try `ssh me@server.example.com` first: it has to work without a password. If it asks for one, make a key with
  `ssh-keygen` unless you have one, then run `ssh-copy-id me@server.example.com` and type the password once more. A server that takes no passwords at all needs your
  public key where you rented it. If your key has a passphrase, add it to your ssh-agent with `ssh-add`. Ports and other options belong in `~/.ssh/config`. Without an
  address, `whodo --add-machine` offers the names that you have there.
- **The server needs your agents, but not whodo.** whodo copies a small helper (about 2 MB to send, 4 to 5 MB there) to `~/.local/share/whodo`, or `whodo` in its
  `XDG_DATA_HOME`. It runs only while whodo is open on your computer; the cat in tmux and the plugins count, too. The helper sends what your agents there do over SSH,
  with their tasks, replies and requests.
- **Start your agents there in tmux:** `tmux new -s work`, then for example `claude`. They go on when your connection ends, and `p` can show them to you.
- **`p` takes you to an agent over there.** If a window on your computer shows its terminal already, that one comes to the front. Else whodo steps aside and shows you its
  tmux on the server. To come back, press `Ctrl+b`, then `d`. If you work in a tmux of your own, it opens there in a new window; then press `Ctrl+b` twice, then `d`. The
  bottom line tells you so for a moment, also if your tmux uses another key.
- **Before you allow, send or stop anything,** whodo shows the name of the computer. It goes only there.
- **To remove one,** `whodo --remove-machine NAME` takes it out of `config.ini` and deletes the helper over there.

whodo cannot find agents inside containers yet.

### When one cannot be seen

Whoever needed you there stays in the list, under *May need you*, with the time when whodo saw the server last. The others leave it after a minute and a half. The
houses of all who were at work stay, with their blinds down, and below them stands why, and how many were at work or needed you. whodo goes on trying, soon at first and
then once a minute. Where only you can help, as with a login that is refused, it waits a quarter of an hour before it tries again: a server locks out whoever it has to
refuse too often, and that would be you. `o` tells more, also what to do, and `r` tries at once. `whodo --machines` checks all of them.

A machine can have more settings in `~/.config/whodo/config.ini`. `--add-machine` has written the first two lines already; add the others right below them:

```ini
[machine.laptop]
ssh = laptop
may-be-off = yes
watch-only = yes
```

- **`may-be-off`:** nobody has to worry when it does not answer. The cat stays calm, and no status line or plugin tells you. Only for the first seconds, until
  that is clear, whodo says that it cannot see it.
- **`watch-only`:** whodo only looks. Agents there get no answer and no message from here, and you cannot stop them. `p` still takes you there.

### What a server can do, and what it cannot

- **whodo uses your own ssh, with your settings.** It opens no port, here or there, and needs no root.
- **Your keys stay here.** whodo forwards neither your ssh-agent nor your screen, and sets up none of your tunnels, even if `~/.ssh/config` asks for that. It never
  confirms who a server is: ssh asks you about that the first time, and if it changes, whodo does not connect. `StrictHostKeyChecking no` turns that off; then
  `--add-machine` warns you.
- **What a server sends is only text to whodo.** It can start or open nothing on your computer, cannot steer your terminal, and cannot pass as another of your
  machines. Only what you see in full can be allowed. While `p` shows you a terminal over there, you see directly what that sends, as with `ssh` itself.
- **What it gets:** your messages and answers to the agents there, what you type while `p` shows you one, the names and descriptions you gave to jobs in your configuration and how they are recognized, your
  language and your time zone. If somebody else has taken it over, he reads that, and can show you agents that do not exist, but only as agents of that server.
- **whodo may do there what your login may do.** `watch-only` is for your own slips; it does not stop somebody who has your key.
- **The helper** comes out of the whodo that you have installed. The server loads nothing from the internet, and starts only what has the right SHA-256.

### Other ways to log in

- **With more than a key,** such as a code from your phone: share a connection of your own, and whodo uses it too. Put this into `~/.ssh/config` and log in once with `ssh`:

  ```
  Host server
    ControlMaster auto
    ControlPath ~/.ssh/%C
    ControlPersist 8h
    ServerAliveInterval 15
  ```
- **Through another server** (`ProxyJump`): connect once by hand, so that ssh knows both. If your keys have a passphrase, add both with `ssh-add`.
- **Tailscale SSH** in check mode wants to be confirmed in the browser now and then. whodo then says that the server does not answer. Connect once by hand, or set
  `"action": "accept"` for it in the policy of your tailnet.

## Phone

- **At the top** is the agent that needs you, with what it asks for, and one large button if whodo can go to its terminal or answer it. It says *Allow or deny*
  for OpenCode and for agents in Paseo.
- **Tap** a group to open it, an agent for its details, or the bar at the bottom. This needs an app that passes taps on.
- **Without taps,** as in Paseo's app on a phone, `←` and `→` turn the pages, `Tab` goes to the next button and `Enter` presses it. An amber mark stands in
  front of that button. `↑` and `↓` choose an agent or scroll, `Esc` goes back. In Paseo whodo then leaves out what would open on the computer.
- **Any window of 32 to 75 columns** and at least 12 lines gets this view, also a narrow pane on your computer. As soon as you press a key there, each button
  names its own.
- **A long request** has to be scrolled to its end before you can allow it, and the place you tap to read on is never the button that
  allows.
- **An agent in a terminal** can be answered from the phone too if it runs in tmux and whodo runs in the same tmux: `p` goes to its tab, and there you type
  as at your desk. Start them with `tmux`, and connect with `tmux attach`. For one on a server it is enough that it runs in tmux there.
- **Notifications** are off until you press `n`. They tell you who needs you, who keeps failing or has ended in the middle of its work, and when memory, disk space
  or a usage limit runs out. Who only may need you is not told. They come while whodo is open, on the computer it runs on, but not in the minute after you have
  come to whodo's own window or pressed a key there, if your terminal tells that (tmux does with `focus-events on`). A Linux computer without a desktop rings the
  terminal's bell instead. For your phone there is [the plugin for Paseo](../plugins/paseo/README.md).

## In tmux

`whodo --tmux` prints what belongs in `~/.tmux.conf`. This adds it there, and the second line makes a running tmux read it:

```sh
whodo --tmux >> ~/.tmux.conf
tmux source ~/.tmux.conf
```

If your settings are in `~/.config/tmux/tmux.conf`, write that name in both lines. The new lines have to come after everything else that sets `status-right`, such as
a theme. They need tmux 3.2 or later.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="readme/tmux-light.webp">
  <img src="readme/tmux-dark.webp" alt="tmux with somebody's work in it, and whodo open above that in an amber frame: Release notes for 2.4 needs you. In the status line below, a small cat with open eyes says the same on an amber ground.">
</picture>

| In the status line | |
|---|---|
| `=^.^=` | Nobody needs you. |
| `=o.o=  Release notes for 2.4 needs you` | On an amber ground; nothing else there is ever lit. Several are counted: `2 agents need you`. |
| `=^.^=  Tax rules for 2027 has a question for you` | It ended with a question, or whodo cannot tell for sure. No light: it can wait. |
| `=-.-=  cannot see dev-01` | whodo cannot see everyone now, as when a server is not reachable. |
| `=^.^=  3 agents have finished` | Since you last looked at whodo, without those in Paseo, which shows that itself. In the same way it tells who left work unfinished or may be stuck. |
| `=-.-=  Problem in config.ini` | There is a mistake in whodo's own settings. Open whodo, and it says where. |
| nothing | whodo does not run: is it on the `PATH` of your tmux? Or something further down sets `status-right` again. |

- **You are not told what you can already see.** An agent that asks for something in a pane on your screen gets 30 seconds of silence first, and if it finishes
  there, you are not told. Once you have been to an agent, it counts as seen.
- **The prefix, then `a`,** opens whodo on top of your work. `p` goes to the agent and closes whodo, `q` only closes it. If you use `a` for something else, change
  the letter in the two `bind` lines.
- **In a narrow terminal** it says less. From 120 columns on there is room for a name, from 80 for a short one or `1 agent needs you`. Below that, as on a phone, the
  cat is at the very end of the line, where tmux cuts nothing off, and has a number beside it: `=o.o=  1` means that one needs you, `=^.^=  1?` that one may.
- **Somewhere else** in the line, write `#(whodo --line)` there yourself, and leave the `if` part out. tmux cuts off what is longer than `status-left-length` or
  `status-right-length`: whodo takes up to 53 columns.
- **For a click on the cat,** with `mouse on` and tmux 3.4 or later:

  ```tmux
  bind -n MouseDown1Status if -F '#{==:#{mouse_status_range},whodo}' {
    display-popup -E -w 90% -h 90% -b rounded -s bg=terminal,fg=terminal -S fg=#ffc45a 'whodo --popup || sleep 5'
  } { switch-client -t = }
  ```
- **Each terminal** that is attached to tmux has a whodo of its own behind this line. On the author's Mac each takes about 3 % of one processor core, with the
  programs that it asks. After an update of whodo it is the new one once you have detached and attached again.
- **To remove it,** delete the lines. This makes tmux forget them, and your sessions go on:

  ```sh
  tmux set -gu status-right \; set -gu status-right-length \; unbind a \; source ~/.tmux.conf
  ```

## Without the screen

`whodo | cat` prints a list instead: first what is urgent and what else is worth a word, then a line for each agent of this computer, with its group, project,
name, what it is doing, its share of the processor, its memory and, if that is known, its cost. Who has left something unfinished is among the idle ones, with
how much is left. Nothing in it moves, and no sign in it needs a color. Where a terminal cannot move its cursor (`TERM=dumb`), plain `whodo` prints the same.

On the screen nothing is told by color alone: each group has its mark and its name, and `NO_COLOR=1` turns all colors off. Only the cat's blink moves by itself.
The cursor of your terminal is always where you are, at the letter you type or at the row or button you have chosen, so that a magnifier can follow it. whodo
has not been tried with a screen reader yet. If you use one, [tell me](https://github.com/ahmetenesdur/whodo/issues) what you hear.

## Scripts

```sh
whodo --json | jq -r '.agents[] | select(.group == "needs") | .name'
```

`whodo --json` prints one look at this computer. Its words are always English. What you will need most:

| Field | |
|---|---|
| `at` | when that was, in seconds since 1970; `time` is the same as a clock on the wall shows it |
| `cpu`, `mem_free` | how busy the computer is and how much of its memory is free, in percent |
| `disk_free`, `disk_total` | in GB |
| `off` | empty, or why agents in Paseo are missing: `closed` if Paseo is, `broken` if it does not answer |
| `mute` | programs that run, but do not tell about their agents; not there if there are none |
| `agents[].group` | `needs`, `working`, `waiting` or `idle` |
| `agents[].doing`, `.question`, `.asks` | what it is doing, what it needs you for, and the question that it has ended with |
| `agents[].requests` | the permissions that it asks for; `complete` tells whether `text` is surely all of it |
| `agents[].plan` | how far its to-do list is: done, all, the step in work; or `null` |
| `agents[].unfinished` | the first twelve steps of what it has left undone |
| `agents[].quiet` | seconds since it did something last, and 0 if nobody knows that |
| `agents[].ended` | that moment in the words of its program, usually in UTC, or `null` |
| `agents[].cpu`, `.mem`, `.usd` | its share of the computer with all that it has started, GB, and its cost in dollars, or `null` if that is not known |
| `others` | what else keeps the computer busy |

It can have your tasks, prompts, commands and the agents' replies in it, long ones shortened, so look at it before you share it. New fields may come at any
time; these keep their names.

**Exit status:** 0 if all is well, 1 if something failed or there is nothing to watch yet, and 2 if whodo cannot tell what you want or there is a mistake in its
settings. Why stands in the standard error, so a pipe gets nothing but the answer. `whodo --machines` prints how each computer is, and ends with 1 if one cannot be seen that is not
marked with `may-be-off`.

For a plugin or a status bar of your own, `whodo --watch` prints a line of JSON when something changes on your machines: who needs
you (`needs`), who may (`maybe`, also one that ended with a question since you last looked at whodo), what the others are doing in a few fixed words, who has
finished and which of them since then (`fresh`), how much one has left of its to-do list (`left`), and how busy each computer is. Of those that have
finished it names about the last 40 of each computer, or fewer while very many are at work, and counts the others (`older`). A list has a few hundred entries at
most. While somebody needs you it prints a line every few seconds, otherwise one or two a minute. The lines have titles, projects and the names of busy programs,
but no commands, questions or replies, and not what is left on a list. It ends when whoever started it closes the pipe to its input.

## Settings

`whodo --init-config` writes a commented example to `~/.config/whodo/config.ini`, or only shows it if you have that file already. Use it to name the jobs of
your own projects and to say more about [your servers](#servers). A whodo that is open notices when the file changes, and begins anew; if there is a mistake in
it, whodo says where and goes on with the settings it had.

What you choose on the screen is in `~/.local/state/whodo/state.json`: the sort order, the language, whether notifications are on and older idle agents are
shown, when you looked last, the cat's name, and what you have read, as numbers and with no word of it. `XDG_CONFIG_HOME` and `XDG_STATE_HOME` move the two files.

whodo looks every few seconds, less often if a look takes long. On the author's Mac, with an M-series processor and dozens of agents, whodo itself takes about 1 % of
one processor core and 50 MB of memory. The programs that it asks, mostly `claude agents`, take about 4 % more.
