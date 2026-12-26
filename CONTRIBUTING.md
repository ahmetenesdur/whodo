# Contributing

Bug reports and ideas are welcome as [issues](https://github.com/ahmetenesdur/whodo/issues). Please open an issue before you start on
a larger change, so that no work is wasted.

```sh
cargo test                                            # run the tests
cargo run -- --demo --machines                        # see the screen with made-up agents on three computers
cargo build --release && python3 docs/screenshot.py   # redraw the screenshots (needs tmux)
```

- `src/collector.rs` gathers information about the computer, and `src/logs` reads the agents' logs.
- `src/words.rs` puts it into words. Every text on the screen needs a Turkish translation; the tests check that.
- `src/screen` draws the screen and handles the keys. It never carries out anything itself: it passes a `Task` to `src/app.rs`, so the
  tests can check that nothing happens without a confirmation.
- `src/machine.rs` and `src/far.rs` are the local and the remote end of a connection.
