# whodo

**See what every one of your AI coding agents is doing, and which one needs you.**

![whodo listing ten agents: one needs permission, four work, two wait](docs/main.svg)

One calm terminal screen for the agents you run with [Paseo](https://paseo.sh) and [omp](https://omp.sh):

- **Who needs you.** Permission requests, questions and failures come first. Allow or deny a request on the spot, with the
  whole command in front of you.
- **Who is stuck.** An agent that waits for a running job is told apart from one that waits for nothing.
- **On which machine.** Agents on your servers join the same list, [over SSH](#several-machines).
- **What each one does**, in plain words: "Running tests", "Waiting for its subagents".
- **What each one uses.** CPU, memory and dollars, including its subagents and the jobs it started. Dollars are an estimate
  at API prices; a subscription is billed differently.

> [!IMPORTANT]
> whodo works on **macOS** and **Linux**, with agents that run in **Paseo** on the **omp** provider. Agents of other
> providers are listed, but without their steps, cost and load. It reads files that Paseo and omp keep for themselves, so
> an update of either can break parts of it until whodo catches up.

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

`~/.local/bin` has to be on your `PATH`. Then run `whodo`, on the computer where the agents run: for a server, connect with
SSH and start it there.

To look around without any agents, try the demo with made-up ones:

```sh
git clone https://github.com/ahmetenesdur/whodo && python3 whodo/docs/demo.py
```

## Keys

| Key | |
|---|---|
| `↑` `↓` | select an agent |
| `Enter` | its details: task, last words, steps, jobs, cost |
| `a` | allow or deny what it asks for |
| `m` | write it a message |
| `x` | stop it |
| `o` | overview: what happened since you last looked, and today's cost by hour |
| `/` | search |
| `s` | change the sorting |
| `i` | show or hide idle agents |
| `n` | notifications on or off; a Linux machine without a desktop rings the terminal's bell instead |
| `l` | English or Turkish |
| `?` | every key, and what the words and colors mean |
| `q` | quit |

## Screenshots

`a` shows what an agent asks for, and lets you decide:

![A permission request with the command and the keys to allow or deny it](docs/permission.svg)

`Enter` shows the details of one agent:

![Details of one agent](docs/details.svg)

`o` shows the overview:

![Overview with cost by hour](docs/overview.svg)

Light terminals get [their own colors](docs/light.svg).

## Several machines

Name your other computers in `~/.config/whodo/config.ini` and their agents join the same screen:

```ini
[machine.server]
ssh = me@server.example.com
```

![Agents of three computers in one list, with a line on top for each computer](docs/machines.svg)

`ssh` is what you type after `ssh` to get there. It has to work without a password; ports and keys belong in
`~/.ssh/config`. The other computer needs Paseo, omp and Python 3.9 or later, but not whodo: it is sent along with every
connection, runs in memory and ends with it. Messages, stops and answers to permission requests go to the machine the agent
runs on.

## What it touches

whodo has no telemetry and makes no network connections, except over SSH to machines you name yourself. It reads local
session logs and process information, and asks the `paseo` command for the list of agents. It acts on an agent only when you
press `a`, `m` or `x` **and** then confirm. A permission request that does not fit on the screen cannot be allowed before you
have scrolled to its end, and one that omp cut short and whodo cannot complete cannot be allowed at all.

## Scripts

`whodo` prints a plain list when its output is not a terminal. `whodo --json` prints everything it knows, always in English.
Both cover the computer they run on:

```sh
whodo --json | jq -r '.agents[] | select(.group == "needs") | .name'
```

## Configuration

Optional. It teaches whodo the names of jobs that only your projects have:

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
python3 docs/screenshot.py              # redraw the screenshots, needs tmux
```

## License

[MIT](LICENSE) © Ahmet Enes Dur
