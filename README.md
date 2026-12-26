# whodo

**Which of my agents is waiting for me?** One calm terminal screen that answers it.

![whodo listing ten agents, with the details of the selected one beside the list](docs/main.svg)

For agents you run with [omp](https://omp.sh) in your terminals, with [Paseo](https://paseo.sh), or both:

- **Who needs you.** Permission requests, questions and failures come first. Allow or deny a request on the spot, with the
  whole command in front of you.
- **Who is stuck.** An agent that waits for a running job is told apart from one that waits for nothing.
- **What came out.** The latest results you have not viewed stay on the list, and `p` takes you to the agent: in the Paseo
  app, or in its terminal.
- **How far each one is** on its own to-do list, and whether two agents change the same file.
- **On which machine.** Agents on your servers join the same list, [over SSH](#several-machines).
- **From your phone.** A narrow terminal gets [its own layout](#on-a-phone).
- **What each one does**, in plain words: "Running tests", "Waiting for its subagents".
- **What each one uses.** CPU, memory and dollars, including its subagents and the jobs it started. Dollars are an estimate
  at API prices; a subscription is billed differently.
- **What is left of your subscriptions.** One line for all accounts together, and in the overview every account with the
  time until it renews.

> [!IMPORTANT]
> whodo works on **macOS** and **Linux**. It reads files that these programs keep for themselves, so an update of one of them
> can break parts of it until whodo catches up.

## What works with what

| | omp in a terminal | omp in Paseo | Claude Code, Codex in Paseo | other agents in Paseo |
|---|:---:|:---:|:---:|:---:|
| who needs you, who is done | ✓ | ✓ | ✓ | ✓ |
| what it does, steps, last words | ✓ | ✓ | ✓ | |
| CPU and memory | ✓ | ✓ | ✓ | |
| cost | ✓ | ✓ | if Paseo knows it | if Paseo knows it |
| allow, deny, message, stop | in its terminal | ✓ | ✓ | ✓ |

You need only one of the two, omp or Paseo. Claude Code and Codex outside of Paseo are not listed.

## Install

With [Homebrew](https://brew.sh), on macOS and Linux:

```sh
brew install ahmetenesdur/tap/whodo
```

With [uv](https://docs.astral.sh/uv/):

```sh
uv tool install git+https://github.com/ahmetenesdur/whodo
```

Or as a single file. It needs nothing but Python 3.9 or later, which most Linux systems and Apple's command line tools
bring along:

```sh
mkdir -p ~/.local/bin
curl -fsSL https://raw.githubusercontent.com/ahmetenesdur/whodo/main/whodo.py -o ~/.local/bin/whodo
chmod +x ~/.local/bin/whodo
```

`~/.local/bin` has to be on your `PATH`.

Then run `whodo`. There is nothing to set up. To look around without any agents, try the demo with made-up ones:

```sh
git clone https://github.com/ahmetenesdur/whodo && python3 whodo/docs/demo.py
```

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
- **Nothing gets installed there.** The machine needs Python 3.9 or later, and Paseo or omp. whodo is sent along with every
  connection, runs in memory and ends with it.
- **Messages, stops and permissions** go to the machine the agent runs on. Its name is part of every question.
- **To take a machine off the screen,** delete its lines in `~/.config/whodo/config.ini`.

Agents that run inside a container on the server are not found yet.

## Keys

| Key | |
|---|---|
| `↑` `↓` | select an agent |
| `Enter` | its details: task, last words, steps, jobs, cost |
| `a` | allow or deny what it asks for (in Paseo) |
| `m` | write it a message (in Paseo) |
| `x` | stop it (in Paseo) |
| `p` | go to it, to read all of it or to answer its question: opens the Paseo app, or brings its terminal to the front. The very tab or pane in tmux, Terminal, iTerm2 and Rex (which needs Remote Control turned on in its settings); elsewhere the app, with the name of the terminal |
| `o` | overview: what happened since you last looked, today's cost by hour, and your subscription limits by account |
| `/` | search |
| `s` | change the sorting |
| `i` | show all idle agents, or only the latest results you have not viewed |
| `n` | notifications on or off; a Linux machine without a desktop rings the terminal's bell instead |
| `l` | English or Turkish |
| `?` | every key, and what the words and colors mean |
| `q` | quit |

From 140 columns on, the details of the selected agent stand beside the list.

## On a phone

In a window under 76 columns, as in a terminal app on a phone, the table turns into cards. Where the app passes taps on,
tap an agent to open it, tap the keys at the bottom, and swipe to scroll. Everything works with the keyboard too.

<img src="docs/phone.svg" alt="The list as cards in a narrow window" width="320">

## Screenshots

`a` shows what an agent asks for, and lets you decide:

![A permission request with the command and the keys to allow or deny it](docs/permission.svg)

`Enter` shows the details of one agent:

![Details of one agent](docs/details.svg)

`o` shows the overview:

![Overview with cost by hour](docs/overview.svg)

Light terminals get [their own colors](docs/light.svg).

## What it touches

whodo has no telemetry and makes no network connections, except over SSH to machines you add yourself. It reads the local
session logs of omp, Claude Code and Codex and process information, and asks the `paseo` command for the list of agents.
Subscription limits come from `omp usage`, which asks your providers with the accounts you gave omp; account names reach
whodo shortened. Without omp, Codex's own log tells its limits.

It acts on an agent only when you press `a`, `m` or `x` **and** then confirm. A permission request that does not fit on the
screen cannot be allowed before you have scrolled to its end, and one that omp cut short and whodo cannot complete cannot be
allowed at all.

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

## Development

Everything is in `whodo.py`, with the standard library only.

```sh
python3 -m unittest discover -s tests   # the tests
python3 docs/demo.py --machines         # the screen with made-up agents on three computers
python3 docs/screenshot.py              # redraw the screenshots, needs tmux
```

## License

[MIT](LICENSE) © Ahmet Enes Dur
