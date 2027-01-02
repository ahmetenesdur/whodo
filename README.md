<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/word-light.svg">
  <img src="docs/readme/word-dark.svg" width="132" alt="whodo">
</picture>
</p>

### See which of your AI coding agents needs you.

<p>
<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/readme/whodo-still.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/whodo-light.webp">
  <img src="docs/readme/whodo-dark.webp" width="838" alt="whodo in use, with a black cat on its window. Release notes for 2.4 needs you: it asks for git push origin release/2.4, and its window is lit. This agent runs in the app Paseo, so it can be allowed right here. Another agent has a question. Six are working, two are waiting, one has finished since you last looked, and one has stopped with a step of its to-do list left.">
</picture>
</p>

All of them on one screen in your terminal: what each one is doing, what has finished, and whether you can walk away.

Start your agents as always. whodo finds [Claude Code](https://code.claude.com), [Codex](https://github.com/openai/codex),
[OpenCode 2](https://opencode.ai) and [omp](https://omp.sh) by itself, in your terminals, in the app [Paseo](https://paseo.sh) and on the servers you add.
No hooks, no special launcher, no telemetry. For macOS and Linux, free and open source.

```sh
brew install ahmetenesdur/tap/whodo
whodo --demo
```

The demo shows made-up agents and touches none of yours; <kbd>q</kbd> quits. Then run `whodo` to see your own. No Homebrew? [Download it](#install).

[Servers](#more-than-one-computer) · [Phone](#and-while-you-are-away) · [tmux, Paseo and Tern](#in-tmux-paseo-and-tern) · [Privacy](#privacy-and-safety) · [Questions](#questions) · [Guide](docs/guide.md)

### What works with what

You see all of them in whodo. Where you answer one depends on where it runs.

| Your agent | Where you answer it |
|---|---|
| Claude Code, Codex or omp in a terminal | In that terminal. <kbd>p</kbd> tries to take you there, also into tmux on a server. |
| OpenCode 2 | In whodo: message, stop, allow or deny. You answer its questions in OpenCode. |
| Claude Code in the Claude app, Codex in the ChatGPT app | In that app. On a Mac, <kbd>p</kbd> brings it to the front. |
| Any agent in Paseo | In whodo: message, stop or deny, and allow shell commands of Claude Code and omp. |

<details>
<summary>What whodo can allow, and what it cannot know for sure</summary>

- **Who needs you** comes first in the list, with the command or the question if whodo knows it.
- **Allowing in Paseo** works once whodo knows the whole command, and then exactly the command you see is run. If a hook of Claude Code
  changed it, that change is left out; decide in Paseo if you rely on such a hook. Other requests, including all of Codex, do not reach whodo in full. You can
  deny those, or decide in Paseo. This needs only the `paseo` command, not the plugin. Questions with several options are answered in Paseo or in the terminal.
- **In OpenCode** a yes counts once, and a no also denies whatever else the same reply asks for. You see the command, or every line that an edit changes. If
  whodo cannot be sure that this is all, as when a file is moved or when a script runs a command, you can deny it, or decide in OpenCode. If a plugin of
  yours changes commands or where they run, decide there too.
- **If whodo is not sure, it says so.** A Codex that runs by itself, as with `codex --no-daemon`, does not always tell whether it waits for you.
  Then it is listed under *May need you*, with a `?` in its window.
- **Costs and usage limits** come mainly from omp. Costs are estimates at API prices; subscriptions are billed differently.
  [More about it](docs/guide.md#what-whodo-knows)

</details>

### Why I made it

I run many projects at once, and I kept losing track of my agents. So I asked one of them to watch the others, and in one day I asked it
more than ten times: "What is finished? What is waiting for me?" Now I look at one screen instead of asking. It calls no AI model, so
looking costs no tokens.

The story in 32 seconds. Turn the sound on:

https://github.com/user-attachments/assets/b351f798-12fb-4e90-9165-2fda666da8f9

### Who needs you?

The first line says it in words. At the bottom are the windows of your agents, side by side like the houses of a street. A ball of yarn means that one
stopped before its to-do list was done. When nobody needs you, you only see the eyes of Nochka, the cat. [All the signs](docs/guide.md#windows-and-terminals)

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/signs-light.webp">
  <img src="docs/readme/signs-dark.webp" width="838" alt="Five windows. Lit, with a black cat in it: needs you. The cat beside a question mark: may need you. A ball of yarn: left unfinished. Two eyes in the dark: nobody needs you. All dark: needs nothing.">
</picture>
</p>

### Can you walk away?

Press <kbd>w</kbd> before you go. It tells you who would stop while you are away, and why: an agent at work does not always keep a Mac awake.
[How whodo knows, and what it cannot know](docs/guide.md#before-you-go)

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/away-light.webp">
  <img src="docs/readme/away-dark.webp" width="838" alt="Not yet: this Mac goes to sleep within 10 min. If you walk away, all 10 agents pause until you are back: nothing keeps this Mac awake, and caffeinate -i in a terminal does. Faster start of the app has stopped, 1 left: Test on Android. No agent waits for you, none is set to ask for permissions, and no usage limit is near. If you close the lid, all 10 pause until you open it. If you quit Paseo and Terminal, 9 of the 10 will stop. If you restart this Mac, all 10 stop, and Crash on rotation works in /tmp, which a restart empties.">
</picture>
</p>

### And while you are away?

Connect to your computer with a terminal app, such as Rex, Paseo or any app for SSH, and run `whodo`. A narrow window has its own view. *Allow or deny* is
there for OpenCode and for agents in Paseo. [Taps, keys and long requests](docs/guide.md#phone)

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/phones-light.webp">
  <img src="docs/readme/phones-dark.webp" width="838" alt="whodo on two phones. On the left Release notes for 2.4 needs you: a cat in a lit window, git push origin release/2.4, and a button, Allow or deny. On the right all is dark, nobody needs you: a window with two eyes and a ball of yarn, one agent left unfinished, nine working, one waiting, and a black cat asleep on top of the phone.">
</picture>
</p>

### What did you miss?

Press <kbd>o</kbd> when you are back: who may be stuck, who has left something unfinished, and who has finished, with what each one said at the end. Below that is
what your omp sessions cost today, at API prices; a subscription is billed differently. [More about the overview](docs/guide.md#the-overview)

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/missed-light.webp">
  <img src="docs/readme/missed-dark.webp" width="838" alt="Same file: api.ts, changed by Offline checkout and Search results page. May be stuck 1: Invoice PDF export, stopped, no jobs running for 25 min. Left unfinished 1: Faster start of the app, 1 left: Test on Android. It starts in 1.7 seconds now. Finished 1: Dark mode contrast. All text now meets the 4.5:1 contrast target. Cost today $71.10 in omp, by hour. Five-hour and seven-day limits used: Claude 62% and 81% on one account, 18% and 35% on another; Codex 12% and 24%.">
</picture>
</p>

### What keeps your computer busy?

Press <kbd>s</kbd> to sort by load. An agent's load includes the tests and builds it started. Below the agents is what else is running.

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/load-light.webp">
  <img src="docs/readme/load-dark.webp" width="838" alt="The six working agents sorted by load: Offline checkout, running tests, leads with 16%. Other load: macOS file indexing (Spotlight) 9%, Xcode 5%, Docker 1% with 3 containers for 2 agents and 1 other, kernel and small jobs 4%.">
</picture>
</p>

<details>
<summary>What is still running in Docker?</summary>

A container can keep running after the agent that started it is done. Press <kbd>Enter</kbd> on Docker's row to see for whom each one runs, what that agent
is doing, and which may have been left behind. whodo only looks; it stops none. [How it knows](docs/guide.md#docker)

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/docker-light.webp">
  <img src="docs/readme/docker-dark.webp" width="838" alt="Containers. Offline checkout, running tests: shop-db-1 with postgres:17 and shop-payments-1 with stripe-mock, for 25 min. Dark mode contrast, done 18 min ago: contrast-preview with node:22, still running after 43 min. No known agent, yours or left behind: blog-db-1 with postgres:16, for 3 days. Each with its load and memory.">
</picture>
</p>

</details>

### More than one computer?

The agents on your servers join the same list, and each computer has its own houses in the street. When one cannot be reached, its blinds go down.

```sh
whodo --add-machine me@server.example.com
```

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/street-light.webp">
  <img src="docs/readme/street-dark.webp" width="838" alt="A street with the houses of four computers: here, where a light is on with a cat in it; studio, where an agent has left something unfinished; frankfurt, with a question mark in a window; and old-laptop, with its blinds down. Below it a line for each: here 34%, studio 58%, frankfurt 9%, each with its memory and disk; old-laptop is not reachable, last seen 16:38, 2 at work then.">
</picture>
</p>

<details>
<summary>What it needs, what it copies there, and how you get to an agent</summary>

Use the name or address you type after `ssh`; it has to work without a password. You install nothing there and open no port: whodo copies a small helper to
`~/.local/share/whodo` over your own SSH. It runs only while whodo runs here; the cat in tmux and the plugins count, too. `whodo --remove-machine NAME` deletes
it again.

If an agent over there runs in tmux, <kbd>p</kbd> shows it to you right here, and when you detach you are back. When a server cannot be reached, whoever needed you
there stays in the list, and whodo tells you when it saw the server last. It cannot find agents inside containers yet.
[Servers that may be off, or are only watched, and what a server gets to see](docs/guide.md#servers)

</details>

### In tmux, Paseo and Tern

You do not have to keep whodo open. In [tmux](https://github.com/tmux/tmux) a small cat sits in the status line, and opens her eyes when an agent needs you:

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/tmux-line-light.webp">
  <img src="docs/readme/tmux-line-dark.webp" width="838" alt="The end of the status line of tmux, twice. First a small cat with closed eyes. Then her eyes are open, on an amber ground: Release notes for 2.4 needs you.">
</picture>
</p>

In the app [Paseo](https://paseo.sh) and the terminal [Tern](https://stencil.so/tern) a small plugin turns on a light, and one press opens whodo right there:

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/lights-light.webp">
  <img src="docs/readme/lights-dark.webp" width="838" alt="whodo in Paseo: a row in the sidebar says 1 needs you, and beside it whodo is open, with a cat in a lit window and the agent that needs you. whodo in Tern: a card with the agents outside Tern, and a cat in the widget bar that says 1 needs you.">
</picture>
</p>

<details>
<summary>Set it up in tmux</summary>

```sh
whodo --tmux >> ~/.tmux.conf
tmux source ~/.tmux.conf
```

This adds [a few lines](src/watch/tmux.conf) to your settings; what you have in your status line stays. If you keep them in `~/.config/tmux/tmux.conf`, write that
name instead. It needs tmux 3.2 or later. The light is for all your agents, also those outside tmux and on your servers.

<kbd>Ctrl</kbd> <kbd>b</kbd>, then <kbd>a</kbd> opens whodo on top of your work, and <kbd>p</kbd> there takes you to the agent.
[How that looks, what the cat says, and how to change it](docs/guide.md#in-tmux)

</details>

<details>
<summary>Set it up in Paseo</summary>

```sh
paseo plugin add ahmetenesdur/whodo
```

It needs Paseo 0.22.4 or later with plugins turned on, and whodo on the computer that Paseo runs on. The light is for all your agents, in Paseo and outside, also on
your phone. Press the row *whodo* in the sidebar to open it; on a computer <kbd>q</kbd> takes you back.

**Its notifications are on from the start,** only for agents outside Paseo: they come when a request still waits for you after 30 seconds, and name the session
and where it runs. In the plugin's settings you can leave the names out or turn them off.

The plugin cannot allow, stop or message an agent itself. Like every plugin in Paseo, it runs with your permissions.
[More about it](plugins/paseo/README.md), [its source](plugins/paseo)

</details>

<details>
<summary>Set it up in Tern</summary>

```sh
tern plugin install github.com/ahmetenesdur/whodo/plugins/tern
```

Then press ⇧⌘P (on Linux Ctrl+Shift+F1), type `whodo` and choose **Add whodo to the widget bar**. The light is for your agents outside Tern, for Tern tells you
about its own. Rest the pointer on the cat to see what they are doing, without leaving the tab you work in; a click opens whodo.

The plugin cannot allow, stop or message an agent itself. Like every plugin in Tern, it runs with your permissions.
[More about it](plugins/tern/README.md), [its source](plugins/tern)

</details>

### Install

`brew install ahmetenesdur/tap/whodo` with [Homebrew](https://brew.sh), on macOS 11 or later and on Linux. A session in a terminal shows up after
its first message. For agents in Paseo, Paseo has to run and `paseo` has to be on your `PATH`. Would you rather have a plain list than a screen?
[`whodo | cat`](docs/guide.md#without-the-screen)

<details>
<summary>Without Homebrew</summary>

Download it into a folder on your `PATH`:

```sh
file="whodo-$(uname -s)-$(uname -m).tar.gz"
curl -fsSLO "https://github.com/ahmetenesdur/whodo/releases/latest/download/$file" &&
  mkdir -p ~/.local/bin && tar -xzf "$file" -C ~/.local/bin whodo
```

GitHub builds the downloads and signs a record of that. To check yours before you start it, run
`gh attestation verify "$file" -R ahmetenesdur/whodo`; [SECURITY.md](SECURITY.md) tells how to do it without `gh`.

If your shell cannot find `whodo`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` or `~/.bashrc`.

</details>

<details>
<summary>Build it, update it, remove it</summary>

With [Rust](https://rustup.rs) 1.89 or later: `cargo install --locked --git https://github.com/ahmetenesdur/whodo`. A build from
source supports only servers with the same system and processor type as yours; the downloads above support Macs and Linux servers with ARM64 and x86-64 processors.

| Installed with | Update | Remove |
|---|---|---|
| Homebrew | `brew upgrade whodo` | `brew uninstall whodo` |
| `curl` | run the commands again | `rm ~/.local/bin/whodo` |
| `cargo` | run the command again | `cargo uninstall whodo` |

Then quit whodo with <kbd>q</kbd> and open it again to see the new version. The cat in tmux is the new one once you have detached and attached again.

Before you remove it, take it out where you set it up: [its lines in tmux](docs/guide.md#in-tmux), `paseo plugin remove whodo`, `tern plugin remove whodo`, and
`whodo --remove-machine NAME` for its helper on a server. The helper is in `~/.local/share/whodo` there; whodo 1.14 and earlier put it into `~/.cache/whodo`.
What stays are your settings, in `~/.config/whodo` and `~/.local/state/whodo`.

</details>

<details>
<summary>Keys</summary>

| Key | |
|---|---|
| <kbd>↑</kbd> <kbd>↓</kbd> <kbd>Enter</kbd> | select an agent, open its details: its task, its latest reply and its last steps |
| <kbd>a</kbd> | allow or deny what it asks for, or else what the first one that needs you asks for (OpenCode, and in Paseo) |
| <kbd>m</kbd> <kbd>x</kbd> | message it, stop it (OpenCode, and in Paseo) |
| <kbd>p</kbd> | go to its terminal, also in tmux on a server, or open it in the Paseo app; if it cannot, it tells you where to look |
| <kbd>o</kbd> | overview: what happened, today's cost and your usage limits |
| <kbd>w</kbd> | before you go: who would stop while you are away, and why |
| <kbd>s</kbd> | sort by project and name, by load or by cost, or by machine if there are several |
| <kbd>n</kbd> | turn notifications on this computer on or off; they are off at first |
| <kbd>l</kbd> | switch to Turkish, and back to English |
| <kbd>c</kbd> | give the cat another name, or none |
| <kbd>?</kbd> | the other keys, and what the words and marks mean |

<kbd>p</kbd> tries to go to the agent's tab in tmux, Terminal, iTerm2, [Rex](https://superlogical.com/rex) and [Tern](https://stencil.so/tern). In Rex, turn on
Remote Control in Settings › General for it. Where whodo cannot go there, it tells you the terminal or project it knows. macOS asks once
whether the app you run whodo in may control Terminal or iTerm2. [Window sizes and other terminals](docs/guide.md#windows-and-terminals)

</details>

### Privacy and safety

- **No telemetry, no server of mine.** Over the network whodo connects only to machines you add. To check your usage limits it runs `omp usage`, which
  contacts your providers with the accounts you set up in omp. The plugin for Paseo sends its notifications the way Paseo does, to your phone too.
- **It acts only when you confirm.** To allow a long permission request, you have to scroll to its end first. If whodo cannot verify the
  full request, you can only deny it, or decide where the agent runs: its description of a command is never taken for the command.
- **It keeps** only its settings, when you last looked at it, and a number for each thing you have read, never its text. The plugin for Tern also keeps
  which finished agents you have seen, by ID and time. From your servers, it gets what your agents do there over SSH.
- **It shows private information:** tasks, replies and commands. What looks like a password is masked in lists, but no such filter is
  perfect. A permission request that you open is shown as it is, and `--json` and what comes over SSH have it in full too. Notifications, the status line
  of tmux and what whodo tells Rex and Tern about its tab name the session, not what it asks for; the title of the tab only says how many need you.
  Check screenshots and the output of `--json` and `--watch` before you share them.

<details>
<summary>What it asks and what it reads</summary>

- **It asks** `claude agents --json --all`, the `paseo` command, and the servers that Codex and OpenCode run on your computer about their sessions: how they are
  doing, and of OpenCode also the latest messages, your first and last prompt and what it waits for. It joins none of them and starts no server. OpenCode's
  server wants a password, which OpenCode keeps in a file for its own windows; whodo reads it there and tells it only to that server.
- **It asks the system** when the computer goes to sleep and what keeps it awake: with `pmset` and `ioreg` on a Mac, with `loginctl`, `systemd-inhibit`,
  `systemd-detect-virt` and `gsettings` on Linux. It changes none of that.
- **It asks tmux,** where it runs in its status line, which panes are on your screen, so that it does not tell you what you see yourself.
- **It asks Docker,** if that runs, for its running containers and how busy they are. It starts, stops and changes none. On Linux it first asks `systemctl`
  whether Docker is just being stopped, for then a question would start it again.
- **It reads** the session logs of Claude Code, Codex and omp, the notes that these programs, OpenCode and Paseo keep about their sessions, the to-do lists
  of Claude Code, and omp's history of your prompts for a session that has no log yet. It reads the settings of Claude Code, OpenCode and omp for whether
  an agent may ask for permission, OpenCode's also for whether its windows have tabs, those of Paseo for other accounts and for what its agents do once
  you quit it or restart, and those of Docker for where its engine is.
- **It reads the system's list of processes,** with their commands, folders, open files and environment, where it looks for a few variables that tell which
  agent each one belongs to and which Docker it uses.

</details>

Found a security issue? See [SECURITY.md](SECURITY.md), which also tells how to verify a download.

### Questions

<details>
<summary>How is it different from <code>claude agents</code>?</summary>

That is a list of Claude Code's own sessions, and whodo asks it for them. whodo puts Codex, OpenCode, omp and
your agents in Paseo beside them, from your servers as well, and tells what keeps the computer busy. If you only use Claude Code on one computer, it may be all you need.

</details>

<details>
<summary>Rex, Tern or Paseo already tells me.</summary>

About the agents inside them, yes. whodo puts the others beside them, and also shows what is
finished and what each one uses.

</details>

<details>
<summary>Do I have to start my agents through whodo?</summary>

No, start them as always. Tools like herdr, claude-squad or agent-deck run your agents for you. whodo looks at those
that already run, and lets you message, stop, allow or deny OpenCode 2 and agents in Paseo.

</details>

<details>
<summary>Does it work with Gemini or Cursor?</summary>

Only if they run in Paseo. There is no version for Windows.

</details>

<details>
<summary>An agent is missing, or something looks wrong.</summary>

**An agent is missing.** With many agents, most idle ones are hidden until you press <kbd>i</kbd>; the latest results stay. Look whether
`claude agents --json --all` names the session of Claude Code, or `paseo ls` the agent in Paseo: whodo asks them. One that Paseo calls `closed`
is listed until you have looked at its result, for three days at most. OpenCode has to be version 2:
[which of its sessions are listed](docs/guide.md#what-whodo-knows)

**It says "may be stuck," but the agent is waiting for something real.** whodo saw no running job. If your project has a command that
waits for its turn, give it a name in the [configuration](docs/guide.md#settings).

**Something looks wrong after an update of an agent.** whodo also reads files that these programs keep for themselves, and their format can
change. A [weekly check](.github/workflows/programs.yml) runs it with the latest Claude Code, Codex, OpenCode, omp and Paseo, but
[tell me](https://github.com/ahmetenesdur/whodo/issues) if you see it first.

</details>

<details>
<summary>Is it ready?</summary>

It is new: the first release was in December 2026, and there were many since. Use the latest one. Earlier ones had
mistakes in how they showed permission requests; [the release notes](https://github.com/ahmetenesdur/whodo/releases) name them.

</details>

<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/end-light.webp">
  <img src="docs/readme/end-dark.webp" width="838" alt="A thread comes in from the left and ends in a neat ball. Beside it sits the black cat.">
</picture>
</p>

Nochka, Russian for "little night".

[Guide](docs/guide.md) · [Releases](https://github.com/ahmetenesdur/whodo/releases) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [MIT](LICENSE) © Ahmet Enes Dur
