# whodo

**Who's doing what? Your AI coding agents on one screen.**

I run many projects at once, and I kept losing track of my agents. So I asked one more agent to watch the others, and in one day I asked it
more than ten times: "What is finished? What is waiting for me?" Now I look at one terminal screen instead of asking.

whodo finds [Claude Code](https://code.claude.com), [Codex](https://github.com/openai/codex) and [omp](https://omp.sh) in the terminals you
already use, and your agents in the [Paseo](https://paseo.sh) app. For macOS and Linux, also over SSH. No hooks, no special launcher, no telemetry.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/hero-light.png">
  <img src="docs/hero-dark.png" alt="Run many agents. Don't lose the thread. A black cat sits beside a knot of twelve threads; from there they run straight, each to its agent in whodo's list. Three have finished since you last looked. Release notes for 2.4 needs you, six agents are working and two are waiting, each with what it is doing and its load.">
</picture>

```sh
brew install ahmetenesdur/tap/whodo
whodo --demo
```

The demo shows made-up agents and touches none of yours; `q` quits. Then run `whodo` to see your own. No Homebrew? [Download it](#install).

- **Who is doing what.** Each agent has a line that says it in plain words: running tests, editing files, waiting for two subagents.
  `Enter` shows its task, its latest reply and its last steps.
- **What is finished.** After a break, press `o`: which agents have finished since you last looked, and what they said at the end.
- **What keeps the computer busy.** CPU and memory of each agent, with the tests and builds it started, and what else is running.
- **Who needs you.** They come first, with the command or the question if whodo knows it. In a [large terminal](docs/guide.md#windows-and-terminals)
  there is a row of small windows, one for each agent, and the one that needs you is lit, with a cat in it.
- **Who may be in trouble.** An agent that may be stuck, or two that changed the same file.

![After a break: three agents have finished since 40 minutes ago, each with the time and its last words. One of them needs a decision](docs/finished.png)

whodo is free and open source. It calls no AI model, so looking costs no tokens.

## What works with what

| | See it | Answer it |
|---|:---:|:---:|
| Claude Code, Codex or omp in a terminal | ✓ | in that terminal; `p` tries to go there, on this computer |
| Your agents in Paseo | ✓ | in whodo: message, stop, deny; allow shell commands of Claude Code and omp |

- **Allowing** works once whodo knows the whole command. Other requests, including all of Codex, do not reach whodo in full. You can
  deny those, or decide in Paseo. This needs only the `paseo` command, not the plugin. Questions with several options are answered in Paseo or in the terminal.
- **If whodo is not sure, it says so.** A Codex without its app server does not always tell whether it waits for you. Then it is listed
  under *Waiting* with a `?`, and its light stays off.
- **Costs and usage limits** come mainly from omp. Costs are estimates at API prices; subscriptions are billed differently.
  [More about it](docs/guide.md#what-whodo-knows)

## Install

[![Tests](https://github.com/ahmetenesdur/whodo/actions/workflows/test.yml/badge.svg)](https://github.com/ahmetenesdur/whodo/actions/workflows/test.yml)
[![Latest release](https://img.shields.io/github/v/release/ahmetenesdur/whodo?label=release)](https://github.com/ahmetenesdur/whodo/releases/latest)

With [Homebrew](https://brew.sh) as above, or download it into a folder on your `PATH`:

```sh
file="whodo-$(uname -s)-$(uname -m).tar.gz"
curl -fsSLO "https://github.com/ahmetenesdur/whodo/releases/latest/download/$file" && mkdir -p ~/.local/bin && tar -xzf "$file" -C ~/.local/bin whodo
```

GitHub builds the downloads and signs a record of that. [SECURITY.md](SECURITY.md) tells how to check a download before you unpack it.

If your shell cannot find `whodo`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` or `~/.bashrc`.

It runs on macOS 11 or later and on Linux. A session in a terminal shows up after its first message. For Claude Code, `claude` has to be
on your `PATH`; for Paseo's agents, Paseo has to run and `paseo` has to be on your `PATH`.

<details>
<summary>Build it, update it, remove it</summary>

With [Rust](https://rustup.rs) 1.89 or later: `cargo install --git https://github.com/ahmetenesdur/whodo`. A build from
source supports only servers with the same system and processor type as yours; the downloads above support Macs and Linux servers with ARM64 and x86-64 processors.

| Installed with | Update | Remove |
|---|---|---|
| Homebrew | `brew upgrade whodo` | `brew uninstall whodo` |
| `curl` | run the commands again | `rm ~/.local/bin/whodo` |
| `cargo` | run the command again | `cargo uninstall whodo` |

Removing it leaves your settings in `~/.config/whodo` and `~/.local/state/whodo`, and the helper in `~/.cache/whodo` on
your servers.

</details>

## Keys

| Key | |
|---|---|
| `↑` `↓` `Enter` | select an agent, open its details |
| `a` | allow or deny what it asks for (in Paseo) |
| `m` `x` | message it, stop it (in Paseo) |
| `p` | go to its terminal, or open it in the Paseo app |
| `o` | overview: what happened, today's cost and your usage limits |
| `n` | turn notifications on or off; they are off by default |
| `l` | English or Turkish |
| `?` | the other keys, and what the words and marks mean |

`p` tries to go to the agent's tab in tmux, Terminal, iTerm2, [Rex](https://superlogical.com/rex) and [Tern](https://stencil.so/tern). In Rex, turn on
Remote Control in Settings › General for it. Where whodo cannot go there, it tells you the terminal or project it knows. macOS asks once
whether whodo may control Terminal or iTerm2. [Window sizes and other terminals](docs/guide.md#windows-and-terminals)

## Your servers

```sh
whodo --add-machine me@server.example.com
```

Use the name or address you type after `ssh`; it has to work without a password. whodo copies a small helper to `~/.cache/whodo` there and
runs it only while you are connected. It cannot find agents inside containers yet. [A picture, keys, ports, removing a machine](docs/guide.md#servers)

## On your phone

Connect to your computer with a terminal app, such as Rex or any app for SSH, and run `whodo`. A narrow window has its own view.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/phone-light.png">
  <img src="docs/phone-dark.png" alt="whodo on two phones. On the left an agent needs you: what it asks for, one large button, and the other agents below. On the right nobody needs you and eight agents are working.">
</picture>

You can tap if the app passes taps on; the keys always work. *Allow or deny* is there only for agents in Paseo.
[Sizes, long requests and notifications](docs/guide.md#phone)

## In Paseo and Tern

Do you already look at Paseo or Tern all day? Both plugins need whodo 1.5.0 or later on that computer. They only show: they cannot allow, stop or
message an agent. Like every plugin in these apps, they run with your permissions.

**[Paseo](https://paseo.sh), also on your phone:** one screen with all your agents, those in Paseo and those in terminals and on your servers.
Who has finished is listed under *Finished*; open one or press *Mark as seen* to clear it. An agent in Paseo opens with a tap, if your app is connected to the Paseo it runs in.

<img src="plugins/paseo/assets/screen.png" alt="whodo in Paseo: 1 agent needs you, 4 at work, 2 finished. Below, each agent with what it is doing: Offline checkout, running tests, 3 of 5 steps, 14% CPU; Nightly import, waiting for its background job, on studio.">

```sh
paseo plugin add git:ahmetenesdur/whodo:plugins/paseo
```

It needs Paseo 0.22.4 or later with plugins turned on. **Its notifications are on from the start,** only for agents outside Paseo: they come when a
request still waits for you after 30 seconds, and name the session and where it runs. Everybody who has access to this Paseo may see them.
In the plugin's settings you can leave the names out or turn them off. [More about it](plugins/paseo/README.md), [its source](plugins/paseo)

**[Tern](https://stencil.so/tern):** a cat in the widget bar. Rest the pointer on it to see what your agents outside Tern are doing, without leaving the
tab you work in.

```sh
tern plugin install github.com/ahmetenesdur/whodo/plugins/tern
```

Then press ⇧⌘P (on Linux Ctrl+Shift+F1), type `whodo` and choose **Add whodo to the widget bar**. [More about it](plugins/tern/README.md), [its source](plugins/tern)

## Privacy and safety

- **No telemetry, no server of mine.** whodo connects only to machines you add. To check your usage limits it runs `omp usage`, which
  contacts your providers with the accounts you set up in omp.
- **It acts only when you confirm.** To allow a long permission request, you have to scroll to its end first. If whodo cannot verify the
  full request, you can only deny it or decide in Paseo: an agent's own description of a command is never taken for the command.
- **It asks** `claude agents --json --all`, the `paseo` command, and the server that Codex runs on your computer for the state of their
  sessions. It joins none of them and starts no server.
- **It reads** the session logs of omp, Claude Code and Codex, the files omp and Paseo keep about running agents, and the system's list
  of processes, with their commands, folders, open files and environment, where it looks for
  a few variables that tell which agent each one belongs to.
- **It keeps** only its settings and when you last pressed a key, nothing of what your agents do. The plugins also keep which finished agents you have seen, by ID and time. From your servers, it gets what
  your agents do there over SSH.
- **It shows private information:** tasks, replies and commands. What looks like a password is masked in lists, but no such filter is
  perfect, and a permission request that you open is shown as it is. Notifications name the session, not what it asks for. Check screenshots and the output of
  `--json` and `--watch` before you share them.

Found a security issue? See [SECURITY.md](SECURITY.md), which also tells how to verify a download.

## Questions

**How is it different from `claude agents`?** That is a list of Claude Code's own sessions, and whodo asks it for them. whodo puts Codex, omp and
Paseo's agents beside them, from your servers as well, and tells what keeps the computer busy. If you only use Claude Code on one computer, it may be all you need.

**Rex, Tern or Paseo already tells me.** About the agents inside them, yes. whodo puts the others beside them, and also shows what is
finished and what each one uses.

**Do I have to start my agents through whodo?** No, start them as always. Tools like herdr, claude-squad or agent-deck run your agents for you. whodo looks at those
that already run; only agents in Paseo you can also message, stop, or answer from it.

**Does it work with Gemini, OpenCode or Cursor?** Only if they run in Paseo. There is no version for Windows.

**An agent is missing.** Older idle agents are hidden until you press `i`. A session of
Claude Code has to appear in `claude agents --json --all`, an agent of Paseo in `paseo ls`.

**It says "may be stuck," but the agent is waiting for something real.** whodo saw no running job. If your project has a command that
waits for its turn, give it a name in the [configuration](docs/guide.md#scripts-and-settings).

**Something looks wrong after an update of an agent.** whodo also reads files that these programs keep for themselves, and their format can
change. A [weekly check](.github/workflows/programs.yml) runs it with the latest Claude Code and Codex, but
[tell me](https://github.com/ahmetenesdur/whodo/issues) if you see it first.

**Was it written by AI?** Claude wrote most of the code, in omp, and other models reviewed it. I decided what it does and tried it on my own agents.

**Is it ready?** It is new: the first release was in December 2026, and there were many since. Use the latest one. Earlier ones had
mistakes in how they showed permission requests; [the release notes](https://github.com/ahmetenesdur/whodo/releases) name them.

## Development

Run `cargo test` for the tests and `cargo run -- --demo --machines` to see the screen. More in [CONTRIBUTING.md](CONTRIBUTING.md).

[MIT](LICENSE) © Ahmet Enes Dur
