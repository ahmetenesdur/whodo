<img src="docs/hero.png" alt="whodo: a black cat sits in a lit window beside the program, which shows that one agent needs you">

# whodo

**See which of your AI coding agents needs you.**

For Claude Code, Codex, [omp](https://omp.sh) and everything in [Paseo](https://paseo.sh), on this computer and on your servers.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/light.png">
  <img src="docs/dark.png" alt="whodo in a wide window. On the left all agents, the one that needs you first, then who works, waits or has finished. On the right what the selected agent asks for, its latest reply, its task, its steps and its cost. Below, a row of dark windows and a lit one with a cat in it.">
</picture>

```sh
brew install ahmetenesdur/tap/whodo
whodo --demo    # made-up agents
whodo           # yours
```

- **Who needs you comes first,** with the command or the question.
- **Every agent has a window.** A light goes on where one needs you. When all are dark, you can do something else.
- **Nothing to set up.** It finds the sessions in all your terminals.
- **Answer agents in Paseo right there.** For the rest, `p` takes you to its terminal on this computer.
- **Also:** who may be stuck, what has finished, which agents change the same file, what it costs, and how much of your plans is
  used.

## Answer without leaving

Press `a` to read the whole command, then `y` to allow it.

![The screen with a question at the bottom: allow git push origin release/2.4? Yes, no, or decide later](docs/permission.png)

The agent goes on, and its light goes out.

![Nobody needs you: every window is dark, and two eyes look out of one](docs/allowed.png)

## What works with what

| | See it | Answer it |
|---|:---:|:---:|
| Claude Code, Codex or omp in a terminal | ✓ | `p` goes there |
| Any agent in Paseo | ✓ | allow, deny, message, stop |

- **Claude Code and Codex** tell whodo themselves what they are doing. A Codex that runs without its shared server does not;
  then whodo reads its log, and where that is not clear, it says that the agent may need you.
- **Questions** with several options are answered in the Paseo app or in the terminal.
- **Costs** are known for omp, and for other agents if Paseo reports them. They are estimates at API prices; subscriptions are
  billed differently.
- **Usage limits** come from omp, for the accounts you set up in it. Without omp, whodo shows what Codex wrote down last.

## Install

With [Homebrew](https://brew.sh) as above, or download it into a folder on your `PATH`:

```sh
mkdir -p ~/.local/bin
curl -fsSL "https://github.com/ahmetenesdur/whodo/releases/latest/download/whodo-$(uname -s)-$(uname -m).tar.gz" | tar -xz -C ~/.local/bin whodo
```

If your shell cannot find `whodo`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` or `~/.bashrc`.

It runs on macOS 11 or later and on Linux. A session in a terminal shows up after its first message. For Claude Code, `claude` has to be
on your `PATH`; for Paseo's agents, Paseo has to run and `paseo` has to be on your `PATH`.

<details>
<summary>Build it, update it, remove it</summary>

With [Rust](https://rustup.rs) 1.89 or later: `cargo install --git https://github.com/ahmetenesdur/whodo`. A build from
source supports only servers with the same system and processor type as yours; the downloads above support all of them.

| Installed with | Update | Remove |
|---|---|---|
| Homebrew | `brew upgrade whodo` | `brew uninstall whodo` |
| `curl` | run the commands again | `rm ~/.local/bin/whodo` |
| `cargo` | run the command again | `cargo uninstall whodo` |

Removing it leaves your settings in `~/.config/whodo` and `~/.local/state/whodo`, and a small file or two in `~/.cache/whodo` on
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
| `?` | the other keys, and what the words and marks mean |

With at least 140 columns and 20 lines, the details of the selected agent stand beside the list. With nine free lines below the list, the
windows appear too.

`p` finds the tab in tmux, Terminal, iTerm2 and [Rex](https://superlogical.com/rex). On a Mac it brings other terminal apps to the front;
where it cannot, it tells you which terminal the agent is in. macOS asks once whether whodo may control Terminal or iTerm2. Over
SSH, `p` works inside tmux and Rex.

## Your servers

```sh
whodo --add-machine me@server.example.com
```

![Agents from three computers in one list, with a line at the top for each computer; a fourth cannot be reached](docs/machines.png)

- **Use the name or address you type after `ssh`.** Ports and other options belong in `~/.ssh/config`. It has to work without a
  password; if it does not yet, `ssh-copy-id` copies your public key there.
- **Nothing to install there** besides your agents. whodo copies a small helper, under 2 MB, to `~/.cache/whodo` on the
  server and runs it only while you are connected.
- **Every confirmation names the machine,** and your answer goes only there.
- **To remove a machine,** delete its section from `~/.config/whodo/config.ini`.

whodo cannot find agents inside containers yet.

## On your phone

Connect to your computer with a terminal app, such as Rex or any app for SSH, and run `whodo`.

- **One line for each agent,** so that most fit above the keyboard. Only who needs you gets more.
- **Tap** an agent for its details, or the button under the selected one to answer. This needs an app that passes taps on; the
  keys always work.
- **Notifications** appear on the computer that whodo runs on, not on the phone.

## While you were away

Press `o` for what happened since you last looked, what today cost, and how much of your plans is used.

![The overview: who needs you, who may be stuck, the cost of each hour, the limits of each account, and what has finished](docs/overview.png)

## Privacy and safety

- **No telemetry, no server.** whodo connects only to machines you add. To check your usage limits it runs `omp usage`, which
  contacts your providers with the accounts you set up in omp.
- **It acts only when you confirm.** To allow a long permission request, you have to scroll to its end first. If whodo cannot verify the
  full request, you can only deny it or decide in Paseo.
- **It asks** `claude agents --json`, the `paseo` command, and the server that Codex runs on your computer for the state of their
  sessions. It joins none of them and starts no server.
- **It reads** the session logs of omp, Claude Code and Codex, the files omp and Paseo keep about running agents, and the system's list
  of processes, with their folders, open files and a few environment variables that tell which agent each one belongs to.
- **It shows private information:** tasks, replies and commands. What looks like a password is masked in lists and notifications, but no such
  filter is perfect, and permission requests are not masked at all. Check screenshots and `--json` output before you share them.

Found a security issue? See [SECURITY.md](SECURITY.md), which also tells how to verify a download.

## Scripts and settings

```sh
whodo --json | jq -r '.agents[] | select(.group == "needs") | .name'
```

`whodo --init-config` writes a commented example, unless a configuration file already exists. Use it to name the jobs of your own
projects. Run `whodo --help` for all other options.

## Questions

**An agent is missing.** Older idle agents are hidden until you press `i`. A session of
Claude Code has to appear in `claude agents --json`, an agent of Paseo in `paseo ls`.

**It says "may be stuck," but the agent is waiting for something real.** whodo saw no running job. If your project has a command that
waits for its turn, give it a name in the [configuration](#scripts-and-settings).

**Something looks wrong after an update of an agent.** whodo also reads files that these programs keep for themselves, and their format can
change. A [weekly check](.github/workflows/programs.yml) runs it with the latest Claude Code and Codex, but
[tell me](https://github.com/ahmetenesdur/whodo/issues) if you see it first.

## Development

Run `cargo test` for the tests and `cargo run -- --demo --machines` to see the screen. More in [CONTRIBUTING.md](CONTRIBUTING.md).

[MIT](LICENSE) © Ahmet Enes Dur
