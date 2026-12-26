# whodo

**See which of your AI coding agents is waiting for you, and answer it from the terminal.**

For agents in [omp](https://omp.sh) and [Paseo](https://paseo.sh), on this computer and on your servers.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/light.svg">
  <img src="docs/dark.svg" alt="whodo lists ten agents. One needs a permission: its command is read and allowed, and the agent works again. Then the details of an agent and the overview of today's cost.">
</picture>

```sh
brew install ahmetenesdur/tap/whodo
whodo --demo    # try it with made-up agents
```

macOS 11 or later, and Linux. [Other ways to install](#install)

- **Who needs you** is always on top. Read the whole command, then allow or deny it.
- **Who is stuck:** waiting for a job that is not running.
- **What came out** while you were away, and which agents change the same file.
- **What it costs:** dollars, CPU and memory for each agent, with its subagents.
- **What is left** of your Claude, Codex and other plans, and when they reset.
- **All your machines** in one list, [over SSH](#your-servers).

## What works with what

You need omp or Paseo; one is enough. Claude Code and Codex are listed when they run in Paseo.

| | omp in a terminal | omp in Paseo | Claude Code, Codex in Paseo | others in Paseo |
|---|:---:|:---:|:---:|:---:|
| who needs you, who is done | ✓ | ✓ | ✓ | ✓ |
| steps, latest reply, CPU, memory | ✓ | ✓ | ✓ | |
| cost of an agent | ✓ | ✓ | if Paseo knows it | if Paseo knows it |
| today's cost by hour | ✓ | ✓ | | |
| allow, deny, message, stop | `p` takes you there | ✓ | ✓ | ✓ |

What is left of your plans comes from omp, for all accounts you gave it. Without omp, only Codex tells it. Dollars are estimates
at API prices; a subscription is billed differently.

## Install

With [Homebrew](https://brew.sh): `brew install ahmetenesdur/tap/whodo`

Or without it, into a folder on your `PATH`:

```sh
mkdir -p ~/.local/bin
curl -fsSL "https://github.com/ahmetenesdur/whodo/releases/latest/download/whodo-$(uname -s)-$(uname -m).tar.gz" | tar -xz -C ~/.local/bin whodo
```

If your shell does not find `whodo` then, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` or `~/.bashrc`.

Then run `whodo`. An omp in a terminal shows up after its first message; for Paseo's agents, Paseo has to run and its `paseo`
command has to be on your `PATH`.

<details>
<summary>Build it, update it, remove it</summary>

With [Rust](https://rustup.rs) 1.89 or later: `cargo install --git https://github.com/ahmetenesdur/whodo`. Such a build reaches
only servers of its own kind, a Mac from a Mac for example; the ready ones above reach all.

| Installed with | Update | Remove |
|---|---|---|
| Homebrew | `brew upgrade whodo` | `brew uninstall whodo` |
| `curl` | run the lines again | `rm ~/.local/bin/whodo` |
| `cargo` | run the line again | `cargo uninstall whodo` |

Settings stay in `~/.config/whodo` and `~/.local/state/whodo`, and on your servers a small file or two in `~/.cache/whodo`.

</details>

## Keys

| Key | |
|---|---|
| `↑` `↓` `Enter` | select an agent, see everything about it |
| `a` | allow or deny what it asks for |
| `m` `x` | write it a message, stop it |
| `p` | go to it: in the Paseo app, or its tab in tmux, Terminal, iTerm2 or [Rex](https://superlogical.com/rex) |
| `o` | overview: what happened, today's cost, what is left of your plans |
| `n` | notifications on; they are off at first |
| `?` | all keys, and what the words and colors mean |

`p` works on the computer whodo runs on. In other terminals on a Mac it brings the app to the front; where it cannot, it tells
you which terminal it is.

## Your servers

```sh
whodo --add-machine me@server.example.com
```

![Agents of three computers in one list, with a line on top for each computer](docs/machines.svg)

- **Use what you type after `ssh`.** It has to work without a password; if it does not yet, `ssh-copy-id` hands over your key.
- **Nothing to install there** besides Paseo or omp. whodo brings a small part of itself, under 2 MB, keeps it in `~/.cache/whodo`
  over there, and runs it only while you are connected.
- **Every question names the machine,** and your answer goes only there.
- **To remove one,** delete its lines in `~/.config/whodo/config.ini`.

Agents inside a container are not found yet.

## On your phone

<img src="docs/phone.svg" alt="The list as cards in a narrow window" width="300" align="right">

Connect to your computer with a terminal app and run `whodo`. A narrow window shows cards. If the app supports mouse events, you
can tap and swipe.

## Privacy and safety

- **No telemetry, no server.** whodo connects only to machines you add. For what is left of your plans it runs `omp usage`, which
  asks your providers with the accounts you gave omp.
- **It acts only when you confirm.** A long permission request can be allowed only after you scrolled to its end, and one that whodo
  does not know in full, or for sure, only denied or decided in Paseo.
- **It reads** the session logs of omp, Claude Code and Codex, the files omp and Paseo keep about running agents, what the `paseo`
  command says, and the system's list of processes, with their open files and a few variables that tell which agent they belong to.
- **It shows private things:** tasks, replies, commands. What looks like a password is masked in lists and notifications, but no such
  filter is perfect, and a permission request is always shown in full. Look before you share a screenshot or `--json`.

The downloads come with checksums and a proof of where they were built: `gh attestation verify FILE -R ahmetenesdur/whodo`. Found a hole? See
[SECURITY.md](SECURITY.md).

## Scripts and settings

```sh
whodo --json | jq -r '.agents[] | select(.group == "needs") | .name'
```

`whodo --init-config` writes a commented example, unless there is a configuration already. In it you can name the jobs of your own
projects. `whodo --help` lists the rest.

## Questions

**An agent is missing.** `paseo ls` has to list it in the same terminal; an omp needs its first message.

**It says "may be stuck", but the agent waits for something real.** whodo saw no running job. If your project has a command that waits
for its turn, name it in the [configuration](#scripts-and-settings).

**Something looks wrong after an update of omp or Paseo.** whodo reads files these programs keep for themselves, so that can
happen. [Tell me](https://github.com/ahmetenesdur/whodo/issues).

## Development

`cargo test`, and `cargo run -- --demo --machines` for the screen. More in [CONTRIBUTING.md](CONTRIBUTING.md).

[MIT](LICENSE) © Ahmet Enes Dur
