<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/hero-light.png">
  <img src="docs/hero-dark.png" alt="When one of your AI agents needs you, its light comes on. A black cat sits beside whodo, in a wide window: on the left all agents, the one that needs you first; on the right what it asks for, its latest reply, its task, its steps and its cost; below, a row of dark windows and a lit one with a cat in it.">
</picture>

# whodo

**See which of your AI coding agents needs you.**

For Claude Code, Codex, [omp](https://omp.sh) and your agents in [Paseo](https://paseo.sh), on this computer and on your servers.

```sh
brew install ahmetenesdur/tap/whodo
whodo --demo    # made-up agents
whodo           # yours
```

- **Who needs you comes first,** with the command or the question.
- **A light goes on.** Under the list stands a street of small windows, one for each agent, as many as fit. The one that needs
  you is lit, with a cat in it. When nobody does, two eyes look out of the dark. This takes [a large terminal](#keys).
- **Nothing to set up.** It finds the sessions in all your terminals.
- **Answer agents in Paseo right there.** For the others, `p` takes you to their terminal on this computer.
- **Also:** who may be stuck, what has finished and which agents change the same file. With omp, also what it costs and how much
  of your plans is used.

## Answer agents in Paseo without leaving

Press `a` to read the whole command, then `y` to allow it. For Claude Code, Codex or omp in a terminal, press `p` to go to that terminal
and answer there.

![The screen with a question at the bottom: allow git push origin release/2.4? Yes, no, or decide later](docs/permission.png)

The agent goes on, and its light goes out.

![Nobody needs you: every window is dark, and two eyes look out of one](docs/allowed.png)

## What works with what

| | See it | Answer it |
|---|:---:|:---:|
| Claude Code, Codex or omp in a terminal | ✓ | `p` goes there, on this computer |
| Your agents in Paseo | ✓ | allow, deny, message, stop |

- **Claude Code and Codex** tell whodo themselves what they are doing. Codex does it through its app server, which it may run without;
  then whodo reads its log, and where that is not clear, the agent stands under *Waiting* with a `?` and its light stays off.
- **Allowing** works for shell commands of omp and Claude Code, once whodo knows the whole command. Paseo tells whodo about other
  requests, like every one of Codex, only in the agent's own words or not in full, so you can deny those or decide in Paseo.
- **Questions** with several options are answered in the Paseo app or in the terminal.
- **Costs** are known for omp, and for other agents if Paseo or their log tells them. They are estimates at API prices; subscriptions
  are billed differently.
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

With at least 140 columns and 20 lines, the details of the selected agent stand beside the list. With nine free lines below the list as
well, the street of windows appears; for `whodo --demo` that takes 142 columns and 48 lines.

`p` finds the tab in tmux, Terminal, iTerm2, [Rex](https://superlogical.com/rex) and [Tern](https://stencil.so/tern). In Rex, turn on
Remote Control in Settings › General for it. On a Mac it brings other terminal apps to the front; where it cannot, it tells you which
terminal the agent is in. macOS asks once whether whodo may control Terminal or iTerm2. Over SSH, `p` works inside tmux and Rex.

In Rex and Tern, the terminal itself tells you when an agent needs you: whodo reports it with the
[Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status), which any terminal may support.

## Your servers

```sh
whodo --add-machine me@server.example.com
```

![Agents from three computers in one list, with a line at the top for each computer; a fourth cannot be reached](docs/machines.png)

- **Use the name or address you type after `ssh`.** Ports and other options belong in `~/.ssh/config`. It has to work without a
  password; if it does not yet, `ssh-copy-id` copies your public key there. If your key has a passphrase, add it to your ssh-agent
  with `ssh-add`.
- **Nothing to install there** besides your agents. whodo copies a small helper (2 MB to send, 3 to 4 MB there) to `~/.cache/whodo`
  on the server and runs it only while you are connected.
- **Every confirmation names the machine,** and your answer goes only there.
- **To remove a machine,** delete its section from `~/.config/whodo/config.ini`.

whodo cannot find agents inside containers yet.

## On your phone

Connect to your computer with a terminal app, such as Rex or any app for SSH, and run `whodo`.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/phone-light.png">
  <img src="docs/phone-dark.png" alt="Two phones on a street at night. On the left an agent needs you: a lit window with a cat, what it asks for and one large button, and its light falls on the ground beside a black cat. On the right all is dark, nobody needs you.">
</picture>

- **One thing at a time.** Whoever needs you, what they ask for, and one large button.
- **Made for a finger.** Tap a group to open it, an agent for its details, or the bar at the bottom. This needs an app that passes taps
  on; the keys always work, and `,` opens More.
- **Any window of 32 to 75 columns** and at least 12 lines gets this view, also a narrow pane on your computer.
- **Nothing is allowed by accident.** A long request has to be read to its end, and the place you tap to read on is never the button that
  allows.
- **Notifications** appear on the computer that whodo runs on. A Linux computer without a desktop rings the terminal's bell
  instead. For your phone there is [the plugin for Paseo](#in-paseo).

## In Tern

[Tern](https://stencil.so/tern) already tells you about the agents in it. The plugin adds those everywhere else: in Paseo, in another
terminal, or on one of your servers.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/tern-light.png">
  <img src="docs/tern-dark.png" alt="Tern's widget bar with an amber cat and the words 2 need you. The card above it: Release notes for 2.4, Claude Code in Paseo asks for permission, 4 min; Nightly import, Codex in a terminal on studio asks for permission, 12 min.">
</picture>

```sh
tern plugin install github.com/ahmetenesdur/whodo/plugins/tern
```

Then press ⇧⌘P (on Linux Ctrl+Shift+F1), type `whodo` and choose **Add whodo to the widget bar**. The cat stays dark until
someone needs you, and a click opens whodo. The plugin only shows; it cannot answer an agent. [More about it](plugins/tern/README.md)

## In Paseo

[Paseo](https://paseo.sh) already tells you about its own agents. The plugin adds those in your terminals and on your servers, and
tells you through Paseo's notifications, also on your phone.

<img src="plugins/paseo/assets/screen.png" alt="Paseo with a lit cat and the number 2 in its sidebar, and a list: Release notes for 2.4, Claude Code asks for permission, Terminal, 4 min; Nightly import, Codex asks for permission, a terminal on studio, 12 min.">

Turn on plugins in Paseo, in the settings of the computer whodo runs on. Then:

```sh
paseo plugin add git:ahmetenesdur/whodo:plugins/paseo
```

You answer in the agent's own terminal; the plugin only shows. [More about it](plugins/paseo/README.md)

## While you were away

Press `o` for what happened since you last looked, or in the last hour, and, with omp, what today cost and how much of your plans is used.

![The overview: who needs you, who may be stuck, the cost of each hour, the limits of each account, and what has finished](docs/overview.png)

## Privacy and safety

- **No telemetry, no server.** whodo connects only to machines you add. To check your usage limits it runs `omp usage`, which
  contacts your providers with the accounts you set up in omp.
- **It acts only when you confirm.** To allow a long permission request, you have to scroll to its end first. If whodo cannot verify the
  full request, you can only deny it or decide in Paseo: an agent's own description of a command is never taken for the command.
- **It asks** `claude agents --json --all`, the `paseo` command, and the server that Codex runs on your computer for the state of their
  sessions. It joins none of them and starts no server.
- **It reads** the session logs of omp, Claude Code and Codex, the files omp and Paseo keep about running agents, and the system's list
  of processes, with their folders, open files and a few environment variables that tell which agent each one belongs to.
- **It shows private information:** tasks, replies and commands. What looks like a password is masked in lists, but no such filter is
  perfect, and a permission request that you open is shown as it is. Notifications name the session, not what it asks for. Check screenshots and `--json` output before you share them.

Found a security issue? See [SECURITY.md](SECURITY.md), which also tells how to verify a download.

## Scripts and settings

```sh
whodo --json | jq -r '.agents[] | select(.group == "needs") | .name'
```

For a plugin or a status bar of your own, `whodo --watch` prints a line of JSON whenever it changes who needs you, on all your machines, and
every few seconds while somebody does.
It leaves out commands, questions and replies, and ends when whoever started it closes the pipe to its input.

`whodo --init-config` writes a commented example, or only shows it if you have a configuration file already. Use it to name the jobs of your own
projects. Run `whodo --help` for all other options.

## Questions

**An agent is missing.** Older idle agents are hidden until you press `i`. A session of
Claude Code has to appear in `claude agents --json --all`, an agent of Paseo in `paseo ls`.

**It says "may be stuck," but the agent is waiting for something real.** whodo saw no running job. If your project has a command that
waits for its turn, give it a name in the [configuration](#scripts-and-settings).

**Something looks wrong after an update of an agent.** whodo also reads files that these programs keep for themselves, and their format can
change. A [weekly check](.github/workflows/programs.yml) runs it with the latest Claude Code and Codex, but
[tell me](https://github.com/ahmetenesdur/whodo/issues) if you see it first.

## Development

Run `cargo test` for the tests and `cargo run -- --demo --machines` to see the screen. More in [CONTRIBUTING.md](CONTRIBUTING.md).

[MIT](LICENSE) © Ahmet Enes Dur
