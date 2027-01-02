# Security

Please report a vulnerability privately: [open a report](https://github.com/ahmetenesdur/whodo/security/advisories/new).
Do not open a public issue for it. You will get an answer within a week.

What matters most here:

- anything that makes whodo act on an agent without your confirmation, or on an agent other than the one shown;
- a permission request that shows something other than what is actually allowed;
- a name, log or machine that makes whodo run a command or control your terminal;
- a server that makes whodo open or write anything on your computer, or that shows itself as another one. While `p` shows you a terminal over there, its output
  reaches yours directly, as with `ssh`;
- anything on a server that makes whodo start another program there than the helper it has brought;
- anything that reaches a session of Claude Code, Codex or omp in a terminal: whodo only looks at these;
- whodo telling the password of OpenCode's server to anybody but that server;
- a password or key that shows up where it should be masked.

Fixes go into the latest release only. Before these releases some permission requests were shown or answered wrongly:
[1.4.1](https://github.com/ahmetenesdur/whodo/releases/tag/v1.4.1), [1.4.3](https://github.com/ahmetenesdur/whodo/releases/tag/v1.4.3),
[1.7.0](https://github.com/ahmetenesdur/whodo/releases/tag/v1.7.0) and [1.12.0](https://github.com/ahmetenesdur/whodo/releases/tag/v1.12.0).

## Check a download

GitHub builds the downloads and signs a record of that. Get the file for your computer, without unpacking it:

```sh
file="whodo-$(uname -s)-$(uname -m).tar.gz"
curl -fsSLO "https://github.com/ahmetenesdur/whodo/releases/latest/download/$file"
```

With GitHub's command `gh`, once you are logged in with `gh auth login`:

```sh
gh attestation verify "$file" -R ahmetenesdur/whodo
```

Without it, compare the checksum:

```sh
curl -fsSLO https://github.com/ahmetenesdur/whodo/releases/latest/download/sha256.txt
shasum -a 256 -c --ignore-missing sha256.txt
```

On a Linux without `shasum`, the last line is `sha256sum -c --ignore-missing sha256.txt`.

Then unpack it: `mkdir -p ~/.local/bin && tar -xzf "$file" -C ~/.local/bin whodo`.
