# Contributing

Bug reports and ideas are welcome as [issues](https://github.com/ahmetenesdur/whodo/issues). Please open an issue before you start on
a larger change, so that no work is wasted.

| | |
|---|---|
| `cargo test` | run the tests |
| `WEEKS=40 cargo test --release a_week` | let a made-up Paseo and its user live for forty weeks; whatever happens, what whodo says has to be true. `cargo test` does two of them |
| `cargo fmt && cargo clippy --all-targets -- -D warnings` | tidy up, as the checks on GitHub want it |
| `cargo run -- --demo --machines` | see the screen with made-up agents on three computers |
| `cargo build --release` | for the next three, which need tmux |
| `python3 tests/live/run.py target/release/whodo` | try it with the real Claude Code and Codex, with OpenCode, omp and Paseo if they are there, and a fake model; needs Node.js. With `--docker` those in a terminal also start a container |
| `python3 docs/how/make.py` | make the pictures of the README again; [how it works, and what it needs](docs/how/README.md) |
| `python3 docs/screenshot.py` | take the pictures of the guide again; needs Google Chrome |

- `src/collector.rs` gathers information about the computer, `src/logs` reads the agents' logs, and `src/direct.rs` asks Claude Code and
  Codex about their sessions. `src/opencode.rs` asks OpenCode's server about its sessions, and tells it what you have confirmed.
- `src/docker.rs` listens to Docker for the containers that run, and finds out which agents use them.
- `src/words.rs` puts it into words. Every text on the screen needs a Turkish translation; the tests check that.
- `src/screen` draws the screen and handles the keys. It never carries out anything itself: it passes a `Task` to `src/app.rs`, so the
  tests can check that nothing happens without a confirmation.
- `src/machine.rs` and `src/far.rs` are the local and the remote end of a connection.
- `src/watch.rs` tells the plugins in `plugins` who needs you, and `src/watch/tmux.rs` puts it into the status line of tmux.
