# whodo

**Which of my agents is waiting for me?**

A terminal dashboard for [omp](https://omp.sh) and [Paseo](https://paseo.sh) agents. See who needs you, what everyone is
doing and what it costs, on one calm screen.

![whodo listing ten agents, with the details of the selected one beside the list](docs/main.svg)

```sh
brew install ahmetenesdur/tap/whodo
```

macOS and Linux, one small program written in Rust, nothing to set up. [Other ways to install](#install). To look around
first, `whodo --demo` shows made-up agents.

- **Who needs you.** Permission requests, questions and failures come first. Allow or deny a request on the spot, with the
  whole command in front of you.
- **Who is stuck.** An agent that waits for a running job is told apart from one that waits for nothing.
- **What came out.** Results you have not viewed stay on the list, and `p` takes you to the agent: in the Paseo app, or in
  its terminal.
- **How far each one is** on its own to-do list, and whether two agents change the same file.
- **What each one uses.** CPU, memory and dollars, including its subagents and the jobs it started.
- **What is left of your subscriptions,** over all accounts, and when each one resets.
- **On which machine.** Agents on your servers join the same list, [over SSH](#several-machines), and a phone gets
  [its own layout](#on-a-phone).

## What works with what

| | omp in a terminal | omp in Paseo | Claude Code, Codex in Paseo | other agents in Paseo |
|---|:---:|:---:|:---:|:---:|
| who needs you, who is done | ✓ | ✓ | ✓ | ✓ |
| what it does, its steps and latest reply | ✓ | ✓ | ✓ | |
| CPU and memory | ✓ | ✓ | ✓ | |
| cost | ✓ | ✓ | if Paseo knows it | if Paseo knows it |
| allow, deny, message, stop | in its terminal | ✓ | ✓ | ✓ |

One of the two is enough. An omp in a terminal can be watched; to answer it, `p` takes you there. Claude Code and Codex
outside of Paseo are not listed.

Dollars are estimates at API prices; a subscription is billed differently.

> [!NOTE]
> whodo reads files that these programs keep for themselves, so an update of one of them can break parts of it until whodo
> catches up. If something looks wrong, [tell me](https://github.com/ahmetenesdur/whodo/issues).

## Install

With [Homebrew](https://brew.sh), on macOS and Linux:

```sh
brew install ahmetenesdur/tap/whodo
```

Or put the program for your system into a folder on your `PATH`:

```sh
mkdir -p ~/.local/bin
curl -fsSL "https://github.com/ahmetenesdur/whodo/releases/latest/download/whodo-$(uname -s)-$(uname -m).tar.gz" | tar -xz -C ~/.local/bin whodo
```

Or build it with [Rust](https://rustup.rs) 1.88 or later: `cargo install --git https://github.com/ahmetenesdur/whodo`

Then run `whodo`. It lists

- an omp in a terminal, once you have sent it a first message;
- the agents in Paseo, if Paseo is running and its `paseo` command is on your `PATH`.

To look around without any agents, run `whodo --demo`. Nothing is read or sent there.

<details>
<summary>Update or remove it</summary>

| Installed with | Update | Remove |
|---|---|---|
| Homebrew | `brew upgrade whodo` | `brew uninstall whodo` |
| `curl` | run the line again | `rm ~/.local/bin/whodo` |
| `cargo` | run the line again | `cargo uninstall whodo` |

Your settings stay in `~/.config/whodo` and `~/.local/state/whodo`; delete them if you no longer want them. Machines you
added keep one file in `~/.cache/whodo`.

</details>

## Several machines

Agents on your servers join the same list:

```sh
whodo --add-machine me@server.example.com
```

![Agents of three computers in one list, with a line on top for each computer](docs/machines.svg)

- **Use what you type after `ssh`** to get there. whodo checks the connection step by step, says what is missing, and
  remembers the machine only if it works. A name of your choice can follow: `whodo --add-machine me@10.0.0.7 frankfurt`.
- **It has to work without a password.** If it does not yet, `ssh-copy-id me@server.example.com` hands over your key.
  Ports and other options belong in `~/.ssh/config`.
- **Nothing to install there.** The machine needs Paseo or omp, and macOS or Linux. whodo carries small parts of itself for
  both and brings the right one along, about 1.5 MB, once per version. It keeps it in `~/.cache/whodo` over there, runs it
  only while you are connected, and downloads nothing.
- **Messages, stops and permissions** go to the machine the agent runs on. Its name is part of every question.
- **To take a machine off the screen,** delete its lines in `~/.config/whodo/config.ini`.

Agents that run inside a container on the server are not found yet.

## Keys

| Key | |
|---|---|
| `↑` `↓` | select an agent |
| `Enter` | its details: task, latest reply, steps, jobs, cost |
| `a` | allow or deny what it asks for (in Paseo) |
| `m` | write it a message (in Paseo) |
| `x` | stop it (in Paseo) |
| `p` | [go to it](#where-p-takes-you), to read everything or to answer its question |
| `o` | overview: what happened since you last looked, today's cost by hour, and your subscription limits by account |
| `/` | search |
| `s` | change the sorting |
| `i` | show all idle agents, or only the five latest results you have not viewed |
| `n` | notifications on or off; a Linux machine without a desktop rings the terminal's bell instead |
| `l` | English or Turkish |
| `?` | every key, and what the words and colors mean |
| `q` | quit |

In a window at least 140 columns wide and 20 rows high, the details of the selected agent stand beside the list.

### Where `p` takes you

- **An agent in Paseo** opens in the Paseo app on this computer.
- **An omp in a terminal:** its very tab or pane comes to the front in tmux, Terminal, iTerm2 and
  [Rex](https://superlogical.com/rex) (turn on Remote Control in its settings). In other terminals on a Mac, the app does. Where neither
  is possible, whodo tells you which terminal it is.

## On a phone

Connect to your computer with a terminal app and run `whodo`. In a window under 76 columns the table turns into cards. If
the app supports mouse events, tap an agent to open it, tap the keys at the bottom, and swipe to scroll. Everything works
with the keyboard too.

<img src="docs/phone.svg" alt="The list as cards in a narrow window" width="320">

## Screenshots

`a` shows what an agent asks for, and lets you decide:

![A permission request with the command and the keys to allow or deny it](docs/permission.svg)

`Enter` shows the details of one agent:

![Details of one agent](docs/details.svg)

`o` shows the overview:

![Overview with cost by hour](docs/overview.svg)

Light terminals get [their own colors](docs/light.svg).

## Privacy and safety

- **No telemetry, no server.** whodo itself connects only to machines you add, over SSH. For your subscription limits it
  runs `omp usage`, which asks your providers with the accounts you gave omp; account names reach whodo shortened. Without
  omp, Codex's own log tells its limits.
- **What it reads:** the local session logs of omp, Claude Code and Codex, process information, and what the `paseo`
  command says about your agents.
- **What it shows** can be private: tasks, replies and commands. What looks like a password or a key is masked in lists,
  steps and notifications, but no such filter is perfect, and a permission request is always shown in full. Look before
  you share a screenshot or the output of `--json`.
- **It acts only when you confirm.** Nothing reaches an agent unless you press `a`, `m` or `x` and then confirm. A
  permission request that does not fit on the screen cannot be allowed before you have scrolled to its end. One that whodo
  does not know in full, or for sure, cannot be allowed at all, only denied or decided in Paseo.

Found a hole? See [SECURITY.md](SECURITY.md).

## Scripts

`whodo` prints a plain list when its output is not a terminal. `whodo --json` prints everything it knows, always in English.
Both cover the computer they run on:

```sh
whodo --json | jq -r '.agents[] | select(.group == "needs") | .name'
```

## Configuration

Optional. Besides your machines, it teaches whodo the names of jobs that only your projects have:

```sh
whodo --init-config   # writes a commented example to ~/.config/whodo/config.ini
```

```ini
# A command that waits for its turn, for example behind a lock
[wait.test-turn]
match = scripts/take-turn.sh
name = Waiting to run tests
```

`whodo --help` lists the files and environment variables.

## Questions

**An agent is missing.** An omp shows up after its first message. For Paseo, `paseo ls` has to list the agent in the same
terminal. Agents inside a container are not found.

**It says "may be stuck", but the agent waits for something real.** whodo saw no running job. If your project has a command
that waits for its turn, name it in the [configuration](#configuration).

**Is it heavy?** It looks every three seconds and needs a few percent of one processor core, nearly all of it for the
system's list of processes and Paseo's answer. When it starts, it reads today's logs once.

## Development

```sh
cargo test                               # the tests
cargo run -- --demo --machines           # the screen with made-up agents on three computers
cargo build --release && python3 docs/screenshot.py   # redraw the screenshots, needs tmux
```

`src/collector.rs` looks at the computer, `src/logs` reads what agents write down, `src/words.rs` puts it into words,
`src/screen` draws and decides, and `src/machine.rs` and `src/far.rs` are the two ends of a connection. The screen never
does anything itself: it hands a `Task` to `src/app.rs`, so the tests can check that nothing happens without a yes.

Bug reports and ideas are welcome as [issues](https://github.com/ahmetenesdur/whodo/issues). Before a larger change, open
one first, so that no work is wasted. Every text on the screen has a Turkish twin; the tests check that.

## License

[MIT](LICENSE) © Ahmet Enes Dur
