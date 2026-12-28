<p>
<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/word-light.svg">
  <img src="docs/readme/word-dark.svg" width="132" alt="whodo">
</picture>
</p>

### Your AI coding agents on one screen.

<p>
<picture>
  <source media="(prefers-reduced-motion: reduce) and (max-width: 600px)" srcset="docs/readme/whodo-narrow-still.webp">
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/readme/whodo-still.webp">
  <source media="(max-width: 600px)" srcset="docs/readme/whodo-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/whodo-light.webp">
  <img src="docs/readme/whodo-dark.webp" width="838" alt="The whole whodo screen in use, with a black cat on its window. At the top: 1 needs you, 1 may be stuck, 6 working, 2 waiting, 4 idle; CPU 44%, memory 52%, today $71.10. The list tells what each agent is doing, with its load and memory. Beside it stand the latest reply, the task and the latest steps of the selected agent. Release notes for 2.4 needs you: it asks for git push origin release/2.4, and its window in the row below is lit. The arrow keys move through the agents, o shows what is finished, s sorts by load. Then a and y allow the request, the light goes out, and the last line says: All dark. Nobody needs you.">
</picture>
</p>

See what each agent is doing, what has finished, what keeps your computer busy, and which one needs you.

whodo finds [Claude Code](https://code.claude.com), [Codex](https://github.com/openai/codex) and [omp](https://omp.sh) in the terminals you
already use, and your agents in the [Paseo](https://paseo.sh) app. For macOS and Linux, also on your servers. No hooks, no special launcher,
no telemetry. Free and open source.

```sh
brew install ahmetenesdur/tap/whodo
whodo --demo
```

The demo shows made-up agents and touches none of yours; <kbd>q</kbd> quits. Then run `whodo` to see your own. No Homebrew? [Download it](#install).

### Who needs you?

In a large terminal every agent has a window. It stays dark while the agent runs by itself. Dark is good news.

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/nobody-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/nobody-light.webp">
  <img src="docs/readme/nobody-dark.webp" width="838" alt="A row of twelve windows, all dark. In one of them two eyes. Below: All dark. Nobody needs you.">
</picture>
</p>

A light means that an agent needs you. Answer it, and its window is dark again. Agents in Paseo you can answer right here. Agents in a
terminal you answer in that terminal: there whodo only watches.

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/needs-you-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/needs-you-light.webp">
  <img src="docs/readme/needs-you-dark.webp" width="838" alt="The same row. The first window is lit, with a black cat in it. Below: Release notes for 2.4 needs you.">
</picture>
</p>

### What is finished?

Press <kbd>o</kbd> after a break. You see who has finished since you last looked, and what each one said at the end.

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/finished-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/finished-light.webp">
  <img src="docs/readme/finished-dark.webp" width="838" alt="Finished 3. 17:16 Tax rules for 2027, Ledger: All 31 rules are in, each with its source. One needs your decision: how to round split invoices. 17:02 Dark mode contrast, Shop: All text now meets the 4.5:1 contrast target. I changed seven colors and left the layout alone. 16:45 Faster start of the app, Atlas: It starts in 1.7 seconds now. Most of the time went into fonts that no screen used.">
</picture>
</p>

### What keeps your computer busy?

Press <kbd>s</kbd> to sort by load. An agent's load includes the tests and builds it started. Below the agents you see what else is running.

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/busy-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/busy-light.webp">
  <img src="docs/readme/busy-dark.webp" width="838" alt="The list sorted by load, with what each agent is doing, a small chart, its load and its memory. Working 6: Offline checkout, running tests, 10%, 1.2 GB; Payment webhooks, checking code, 3%; Onboarding in Spanish, waiting for 2 subagents, 2%; Search results page, editing files, 1%; Photo upload retries, thinking, 1%; Map tile cache, reading code and logs, 0%. Waiting 2: Crash on rotation, 2%; Invoice PDF export, turn ended, no jobs running for 25 minutes. Idle 4. Other load: macOS file indexing (Spotlight) 11%, Xcode 6%, kernel and small jobs 7%.">
</picture>
</p>

### Who may be in trouble?

An agent that may be stuck, or two that changed the same file.

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/trouble-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/trouble-light.webp">
  <img src="docs/readme/trouble-dark.webp" width="838" alt="Same file: api.ts, changed by Offline checkout and Search results page. May be stuck 1: 16:55 Invoice PDF export, Ledger. Turn ended, no jobs running (25 min).">
</picture>
</p>

### What did today cost?

By the hour, and how much of your limits is used. The numbers come mainly from omp; costs are estimates at API prices.

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/cost-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/cost-light.webp">
  <img src="docs/readme/cost-dark.webp" width="838" alt="Cost today $71.10, as bars by the hour: most of it between 9 and 17 o'clock, the highest bar at 14. Limits used, and time until the reset. Claude, two accounts: 62% of 5 hours and 81% of 7 days; 18% and 35%. Codex: 12% and 24%.">
</picture>
</p>

### What about your servers?

The agents on your servers join the same list.

```sh
whodo --add-machine me@server.example.com
```

Use the name or address you type after `ssh`; it has to work without a password. whodo copies a small helper to `~/.cache/whodo` there and
runs it only while you are connected. It cannot find agents inside containers yet. [Keys, ports, removing a machine](docs/guide.md#servers)

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/servers-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/servers-light.webp">
  <img src="docs/readme/servers-dark.webp" width="838" alt="At the top a line for each computer: here, CPU 34%, memory 52%, today $34.13; studio, 58%, 39%, $27.02; frankfurt, 9%, 63%, $9.95; old-laptop, not reachable, trying again. Below, all agents in one list with the computer each one runs on: Release notes for 2.4 here, Map tile cache and Onboarding in Spanish on studio, Payment webhooks on frankfurt, and the others here.">
</picture>
</p>

### And when you are away from your desk?

Connect to your computer with a terminal app, such as Rex or any app for SSH, and run `whodo`. A narrow window has its own view. You can
tap if the app passes taps on; the keys always work. *Allow or deny* is there only for agents in Paseo.
[Sizes, long requests and notifications](docs/guide.md#phone)

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/phones-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/phones-light.webp">
  <img src="docs/readme/phones-dark.webp" width="838" alt="whodo on two phones. On the left a lit window with a cat: Release notes for 2.4 needs your permission. It asks for git push origin release/2.4, with one large button, Allow or deny, and the other agents below. On the right a dark window with two eyes: All dark. Nobody needs you. 8 working, 1 waiting. A black cat sleeps on top of this phone.">
</picture>
</p>

### In Paseo and in Tern

Do you already look at [Paseo](https://paseo.sh) or [Tern](https://stencil.so/tern) all day? whodo has a plugin for each. They only show:
they cannot allow, stop or message an agent.

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/plugins-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/plugins-light.webp">
  <img src="docs/readme/plugins-dark.webp" width="838" alt="On the left whodo in Paseo: 1 agent needs you, 4 at work, 2 finished. Release notes for 2.4 asks for permission; Tax rules for 2027 and Faster start screen are finished; Offline checkout, Search results page, Map tile cache and Nightly import are at work. On the right whodo in Tern: a panel with the agents outside Tern, and below it a cat in the widget bar that says 1 needs you.">
</picture>
</p>

The Paseo plugin sends notifications from the start, for agents outside Paseo; you can turn them off in its settings.

```sh
paseo plugin add git:ahmetenesdur/whodo:plugins/paseo
tern plugin install github.com/ahmetenesdur/whodo/plugins/tern
```

<details>
<summary>What the plugins need, and more about the notifications</summary>

Both plugins need whodo 1.5.0 or later on that computer. Like every plugin in these apps, they run with your permissions.

**[Paseo](https://paseo.sh), also on your phone:** one screen with all your agents, those in Paseo and those in terminals and on your servers.
Who has finished is listed under *Finished*; open one or press *Mark as seen* to clear it. An agent in Paseo opens with a tap, if your app is
connected to the Paseo it runs in.

It needs Paseo 0.22.4 or later with plugins turned on. **Its notifications are on from the start,** only for agents outside Paseo: they come when a
request still waits for you after 30 seconds, and name the session and where it runs. Everybody who has access to this Paseo may see them.
In the plugin's settings you can leave the names out or turn them off. [More about it](plugins/paseo/README.md), [its source](plugins/paseo)

**[Tern](https://stencil.so/tern):** a cat in the widget bar. Rest the pointer on it to see what your agents outside Tern are doing, without leaving the
tab you work in. After the installation press ⇧⌘P (on Linux Ctrl+Shift+F1), type `whodo` and choose **Add whodo to the widget bar**.
[More about it](plugins/tern/README.md), [its source](plugins/tern)

</details>

### Why I made it

I run many projects at once, and I kept losing track of my agents. So I asked one more agent to watch the others, and in one day I asked it
more than ten times: "What is finished? What is waiting for me?" Now I look at one screen instead of asking. It calls no AI model, so
looking costs no tokens.

https://github.com/user-attachments/assets/57e7b677-b620-4989-a48c-b02e945a3cfc

### What works with what

| | See&nbsp;it | Answer it |
|---|:---:|---|
| Claude Code, Codex or omp in a terminal | ✓ | in that terminal; <kbd>p</kbd> tries to go there, on this computer |
| Your agents in Paseo | ✓ | in whodo: message, stop, deny; allow shell commands of Claude Code and omp |

<details>
<summary>What whodo can allow, and what it cannot know for sure</summary>

- **Who needs you** comes first in the list, with the command or the question if whodo knows it.
- **Allowing** works once whodo knows the whole command. Other requests, including all of Codex, do not reach whodo in full. You can
  deny those, or decide in Paseo. This needs only the `paseo` command, not the plugin. Questions with several options are answered in Paseo or in the terminal.
- **If whodo is not sure, it says so.** A Codex without its app server does not always tell whether it waits for you. Then it is listed
  under *Waiting* with a `?`, and its light stays off.
- **Costs and usage limits** come mainly from omp. Costs are estimates at API prices; subscriptions are billed differently.
  [More about it](docs/guide.md#what-whodo-knows)

</details>

### Install

`brew install ahmetenesdur/tap/whodo` with [Homebrew](https://brew.sh), on macOS 11 or later and on Linux. A session in a terminal shows up after
its first message. For Claude Code, `claude` has to be on your `PATH`; for Paseo's agents, Paseo has to run and `paseo` has to be on your `PATH`.

<details>
<summary>Without Homebrew</summary>

Download it into a folder on your `PATH`:

```sh
file="whodo-$(uname -s)-$(uname -m).tar.gz"
curl -fsSLO "https://github.com/ahmetenesdur/whodo/releases/latest/download/$file" && mkdir -p ~/.local/bin && tar -xzf "$file" -C ~/.local/bin whodo
```

GitHub builds the downloads and signs a record of that. [SECURITY.md](SECURITY.md) tells how to check a download before you unpack it.

If your shell cannot find `whodo`, add `export PATH="$HOME/.local/bin:$PATH"` to `~/.zshrc` or `~/.bashrc`.

</details>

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

<details>
<summary>All keys</summary>

| Key | |
|---|---|
| <kbd>↑</kbd> <kbd>↓</kbd> <kbd>Enter</kbd> | select an agent, open its details: its task, its latest reply and its last steps |
| <kbd>a</kbd> | allow or deny what it asks for (in Paseo) |
| <kbd>m</kbd> <kbd>x</kbd> | message it, stop it (in Paseo) |
| <kbd>p</kbd> | go to its terminal, or open it in the Paseo app |
| <kbd>o</kbd> | overview: what happened, today's cost and your usage limits |
| <kbd>s</kbd> | sort by name, load or cost |
| <kbd>n</kbd> | turn notifications on or off; they are off by default |
| <kbd>l</kbd> | English or Turkish |
| <kbd>?</kbd> | the other keys, and what the words and marks mean |

<kbd>p</kbd> tries to go to the agent's tab in tmux, Terminal, iTerm2, [Rex](https://superlogical.com/rex) and [Tern](https://stencil.so/tern). In Rex, turn on
Remote Control in Settings › General for it. Where whodo cannot go there, it tells you the terminal or project it knows. macOS asks once
whether whodo may control Terminal or iTerm2. [Window sizes and other terminals](docs/guide.md#windows-and-terminals)

</details>

### Privacy and safety

- **No telemetry, no server of mine.** whodo connects only to machines you add. To check your usage limits it runs `omp usage`, which
  contacts your providers with the accounts you set up in omp.
- **It acts only when you confirm.** To allow a long permission request, you have to scroll to its end first. If whodo cannot verify the
  full request, you can only deny it or decide in Paseo: an agent's own description of a command is never taken for the command.
- **It keeps** only its settings and when you last pressed a key, nothing of what your agents do. The plugins also keep which finished agents you have
  seen, by ID and time. From your servers, it gets what your agents do there over SSH.

<details>
<summary>What it asks, what it reads, and the private things it shows</summary>

- **It asks** `claude agents --json --all`, the `paseo` command, and the server that Codex runs on your computer for the state of their
  sessions. It joins none of them and starts no server.
- **It reads** the session logs of omp, Claude Code and Codex, the files omp and Paseo keep about running agents, and the system's list
  of processes, with their commands, folders, open files and environment, where it looks for
  a few variables that tell which agent each one belongs to.
- **It shows private information:** tasks, replies and commands. What looks like a password is masked in lists, but no such filter is
  perfect, and a permission request that you open is shown as it is. Notifications name the session, not what it asks for. Check screenshots and the output of
  `--json` and `--watch` before you share them.

</details>

Found a security issue? See [SECURITY.md](SECURITY.md), which also tells how to verify a download.

### Questions

<details>
<summary>How is it different from <code>claude agents</code>?</summary>

That is a list of Claude Code's own sessions, and whodo asks it for them. whodo puts Codex, omp and
Paseo's agents beside them, from your servers as well, and tells what keeps the computer busy. If you only use Claude Code on one computer, it may be all you need.

</details>

<details>
<summary>Rex, Tern or Paseo already tells me.</summary>

About the agents inside them, yes. whodo puts the others beside them, and also shows what is
finished and what each one uses.

</details>

<details>
<summary>Do I have to start my agents through whodo?</summary>

No, start them as always. Tools like herdr, claude-squad or agent-deck run your agents for you. whodo looks at those
that already run; only agents in Paseo you can also message, stop, or answer from it.

</details>

<details>
<summary>Does it work with Gemini, OpenCode or Cursor?</summary>

Only if they run in Paseo. There is no version for Windows.

</details>

<details>
<summary>An agent is missing, or something looks wrong.</summary>

**An agent is missing.** Older idle agents are hidden until you press <kbd>i</kbd>. A session of
Claude Code has to appear in `claude agents --json --all`, an agent of Paseo in `paseo ls`.

**It says "may be stuck," but the agent is waiting for something real.** whodo saw no running job. If your project has a command that
waits for its turn, give it a name in the [configuration](docs/guide.md#scripts-and-settings).

**Something looks wrong after an update of an agent.** whodo also reads files that these programs keep for themselves, and their format can
change. A [weekly check](.github/workflows/programs.yml) runs it with the latest Claude Code and Codex, but
[tell me](https://github.com/ahmetenesdur/whodo/issues) if you see it first.

</details>

<details>
<summary>Was it written by AI? Is it ready?</summary>

Claude wrote most of the code, in omp, and other models reviewed it. I decided what it does and tried it on my own agents.

It is new: the first release was in December 2026, and there were many since. Use the latest one. Earlier ones had
mistakes in how they showed permission requests; [the release notes](https://github.com/ahmetenesdur/whodo/releases) name them.

</details>

<p>
<picture>
  <source media="(max-width: 600px)" srcset="docs/readme/end-narrow.webp">
  <source media="(prefers-color-scheme: light)" srcset="docs/readme/end-light.webp">
  <img src="docs/readme/end-dark.webp" width="838" alt="A thread comes in from the left and ends in a neat ball. Beside it sits the black cat.">
</picture>
</p>

[Guide](docs/guide.md) · [Releases](https://github.com/ahmetenesdur/whodo/releases) · [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [MIT](LICENSE) © Ahmet Enes Dur
