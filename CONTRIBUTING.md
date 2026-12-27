# Contributing

Bug reports and ideas are welcome as [issues](https://github.com/ahmetenesdur/whodo/issues). Please open an issue before you start on
a larger change, so that no work is wasted.

```sh
cargo test                                            # run the tests
cargo fmt && cargo clippy --all-targets               # tidy up; the checks on GitHub accept no warning
cargo run -- --demo --machines                        # see the screen with made-up agents on three computers
cargo build --release                                 # for the next two, which need tmux
python3 tests/live/run.py target/release/whodo        # try it with the real Claude Code and Codex, and a fake model
FONT=fonts/webfonts python3 docs/screenshot.py        # take the pictures again; needs Google Chrome and JetBrains Mono
```

- `src/collector.rs` gathers information about the computer, `src/logs` reads the agents' logs, and `src/direct.rs` asks Claude Code and
  Codex about their sessions.
- `src/words.rs` puts it into words. Every text on the screen needs a Turkish translation; the tests check that.
- `src/screen` draws the screen and handles the keys. It never carries out anything itself: it passes a `Task` to `src/app.rs`, so the
  tests can check that nothing happens without a confirmation.
- `src/machine.rs` and `src/far.rs` are the local and the remote end of a connection.
