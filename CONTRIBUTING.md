# Contributing

Bug reports and ideas are welcome as [issues](https://github.com/ahmetenesdur/whodo/issues). Before a larger change, open one first,
so that no work is wasted.

```sh
cargo test                                            # the tests
cargo run -- --demo --machines                        # the screen with made-up agents on three computers
cargo build --release && python3 docs/screenshot.py   # redraw the pictures, needs tmux
```

- `src/collector.rs` looks at the computer, and `src/logs` reads what agents write down.
- `src/words.rs` puts it into words. Every text on the screen has a Turkish twin; the tests check that.
- `src/screen` draws and decides. It never does anything itself: it hands a `Task` to `src/app.rs`, so the tests can check that nothing
  happens without a yes.
- `src/machine.rs` and `src/far.rs` are the two ends of a connection.
