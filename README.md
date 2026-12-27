<img src="docs/hero.png" alt="whodo: a black cat sits in a lit window beside the program, which shows that one agent needs you">

# whodo

**See which of your AI coding agents need you, and answer them from the terminal.**

For agents in [omp](https://omp.sh) and [Paseo](https://paseo.sh), on this computer and on your servers.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/light.svg">
  <img src="docs/dark.svg" alt="whodo lists agents in groups. One asks for permission: its command is reviewed and allowed, and the agent resumes its work. Then come the details of an agent and an overview with today's cost.">
</picture>

```sh
brew install ahmetenesdur/tap/whodo
whodo --demo    # try it with made-up agents
```

macOS 11 or later and Linux. [Other ways to install](#install)

- **Who needs you** comes first. Read the whole command, then allow or deny it.
- **Who may be stuck,** waiting for a job that is not running.
- **What finished** while you were away, and which agents changed the same file.
- **What it costs:** estimated dollars, CPU and memory for each agent, including its subagents.
- **How much you have used** of your Claude, Codex and other plans, and when the limits reset.
- **All your machines** in one list, [over SSH](#your-servers).

## What works with what

You need either omp or Paseo. Claude Code and Codex are listed when they run in Paseo.

| | omp in a terminal | omp in Paseo | Claude Code, Codex in Paseo | others in Paseo |
|---|:---:|:---:|:---:|:---:|
| who needs you, who has finished | ✓ | ✓ | ✓ | ✓ |
| steps, latest reply, CPU, memory | ✓ | ✓ | ✓ | |
| cost of an agent | ✓ | ✓ | if Paseo reports it | if Paseo reports it |
| today's cost by hour | ✓ | ✓ | | |
| allow, deny, message, stop | in its terminal; `p` finds it | ✓ | ✓ | ✓ |

Usage limits come from omp, for the accounts you set up in it and as far as their providers report them. Without omp, whodo shows
the limits that Codex wrote down last. Costs are estimates at
API prices; subscriptions are billed differently.

## Install

With [Homebrew](https://brew.sh): `brew install ahmetenesdur/tap/whodo`

Or download it into a folder on your `PATH`:

```sh
mkdir -p ~/.local/bin
curl -fsSL "https://github.com/ahmetenesdur/whodo/releases/latest/download/whodo-$(uname -s)-$(uname -m).tar.gz" | tar -xz -C ~/.local/bin whodo
```

If your shell cannot find `whodo`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` or `~/.bashrc`.

Then run `whodo`. An omp session in a terminal shows up after its first message. To see Paseo agents, make sure that Paseo is
running and that `paseo` is on your `PATH`.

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
| `a` | allow or deny what it asks for |
| `m` `x` | message it, stop it |
| `p` | open it in the Paseo app, or switch to its tab in tmux, Terminal, iTerm2 or [Rex](https://superlogical.com/rex) |
| `o` | overview: what happened, today's cost and your usage limits |
| `n` | turn notifications on or off; they are off by default |
| `?` | the other keys, and what the labels and colors mean |

`p` works on the computer whodo runs on. On a Mac, it brings other terminal apps to the front. Where it cannot, it
tells you which terminal the agent is in.

## Your servers

```sh
whodo --add-machine me@server.example.com
```

![Agents from three computers in one list, with a line at the top for each computer](docs/machines.svg)

- **Use the name or address you type after `ssh`.** Ports and other options belong in `~/.ssh/config`. It has to work without a
  password; if it does not yet, `ssh-copy-id` copies your public key there.
- **Nothing to install there** besides Paseo or omp. whodo copies a small helper, under 2 MB, to `~/.cache/whodo` on the
  server and runs it only while you are connected.
- **Every confirmation names the machine,** and your answer goes only there.
- **To remove a machine,** delete its section from `~/.config/whodo/config.ini`.

whodo cannot find agents inside containers yet.

## On your phone

<img src="docs/phone.svg" alt="The list as cards in a narrow window" width="300" align="right">

Connect to your computer with a terminal app and run `whodo`. A narrow window shows cards. If the app supports mouse events, you
can tap and swipe.

## Privacy and safety

- **No telemetry, no server.** whodo connects only to machines you add. To check your usage limits it runs `omp usage`, which
  contacts your providers with the accounts you set up in omp.
- **It acts only when you confirm.** To allow a long permission request, you have to scroll to its end first. If whodo cannot verify the
  full request, you can only deny it or decide in Paseo.
- **It reads** the session logs of omp, Claude Code and Codex, the files omp and Paseo keep about running agents, the output of the
  `paseo` command, and the system's list of processes, with their open files and a few environment variables that tell which agent
  each one belongs to.
- **It shows private information:** tasks, replies and commands. What looks like a password is masked in lists and notifications, but no such
  filter is perfect, and permission requests are not masked at all. Check screenshots and `--json` output before you share them.

The downloads come with checksums and proof of where they were built: `gh attestation verify FILE -R ahmetenesdur/whodo`. Found a
security issue? See
[SECURITY.md](SECURITY.md).

## Scripts and settings

```sh
whodo --json | jq -r '.agents[] | select(.group == "needs") | .name'
```

`whodo --init-config` writes a commented example, unless a configuration file already exists. Use it to name the jobs of your own
projects. Run `whodo --help` for all other options.

## Questions

**An agent is missing.** Older idle agents are hidden until you press `i`. Paseo agents have to appear in `paseo ls` in the same terminal. An omp session appears after its first message.

**It says "may be stuck," but the agent is waiting for something real.** whodo saw no running job. If your project has a command that
waits for its turn, give it a name in the [configuration](#scripts-and-settings).

**Something looks wrong after updating omp or Paseo.** whodo reads internal files of these programs, and their format can change. [Tell me](https://github.com/ahmetenesdur/whodo/issues).

## Development

Run `cargo test` for the tests and `cargo run -- --demo --machines` to see the screen. More in [CONTRIBUTING.md](CONTRIBUTING.md).

[MIT](LICENSE) © Ahmet Enes Dur
