# How the pictures of the README are made

Every picture shows the real program. `make.py` starts `whodo --demo` in a tmux of its own, presses the keys at exact seconds, and draws what
the program shows with your own `docs/screenshot.py`. So after a change of the program you only run it again.

Only `lights` is different: it is cut out of four pictures of Paseo and Tern, which are taken by hand. Take those again first.

```sh
cargo build --release
pip3 install pillow numpy
python3 docs/how/make.py
```

This makes everything and takes about seven minutes. For less, name what you want: `docs/how/make.py moving` is the moving picture at the top with its
stills, `docs/how/make.py missed load` only these parts, and `--only light` one version of them.

It needs tmux, Google Chrome (or `CHROME=path`) and Python 3.9 or later. Put this folder anywhere inside the repository, or name the repository with
`--repo path`. It runs with a home folder of its own, so your settings stay as they are. At the end it says so if a file is too large:
3 MB for the moving picture, 7 MB for all together.

## The moving picture: keys and seconds

The plan stands at the top of `moving.py`. Change it there: keys, seconds, words, sizes.

`whodo-dark.webp` and `whodo-light.webp`: 112 columns, 41 lines, 20.4 seconds, 838 px wide, twice as sharp.

| Second | Key | What happens | The words above |
|---|---|---|---|
| 0 | | nothing for a moment; the cat's tail moves once | Who needs me? |
| 2.6 | `a` | whodo shows the command and asks; a note behind the key says that this agent runs in Paseo | |
| 4.2 | `y` | allowed: the light goes out, in the program and on the cat | |
| 5.2 | | another agent has ended with a question: a faint light | One has a question. |
| 6.6 | `m` | a message to it, and again a note that it runs in Paseo; from 7.4 on, "Once." is typed | |
| 9.0 | `Enter` | whodo asks whether to send it | |
| 10.4 | `y` | sent: all dark | Nobody needs me. |
| 12.4 | `w` | before you go: nothing keeps this Mac awake | Can I go? |
| 16.1 | `Esc` | the user does what the page says | $ caffeinate -i |
| 17.3 | `w` | the same page again: you can go; the cat dozes off | Now I can. |
| 20.4 | | from the beginning | |

In the demo the page before leaving says at first that nothing keeps the Mac awake, and from the second time on that `caffeinate` does.

`whodo-still.webp` is the first moment, for everybody who has switched movement off.

## The parts

`parts.py` cuts them out of whole screens. It finds the lines by their words and stops if a word is missing.

| Picture | Screen | Keys | What of it |
|---|---|---|---|
| `signs` | 86 × 9 | none; `a` `y`; the answers; and the details of the one that left something unfinished | one window of each street, from loud to quiet, with our words below |
| `away` | 84 × 26 | the answers, `w` | from "Not yet: …" to the last way to leave |
| `phones` | 44 × 36 | none; the answers | the whole screen, twice |
| `missed` | 84 × 50 | `o` | "Same file", and from MAY BE STUCK to the end of LIMITS |
| `load` | 102 × 50 | `s` | WORKING and OTHER LOAD |
| `docker` | 84 × 30 | `/docker` `Enter` `End` `Enter` | from CONTAINERS to the last one |
| `street` | 84 × 54, `--machines` | | the houses of each computer, and the computers below them |
| `tmux-line` | 122 × 36 | | the end of the status line, calm and with a light, in a tmux set up with what `whodo --tmux` prints |
| `lights` | | | the upper part of `docs/paseo-dark.png`, `paseo-light.png` and of the card in `docs/tern-dark.png`, `tern-light.png` |
| `tmux` | 122 × 36 | prefix, `a` | the whole screen of that tmux, with a few lines of work in it; it is in the guide |

- **The answers:** `a` `y` allows what the first agent asks for, and `m` `Once.` `Enter` `y` answers the question of the other one. A small window takes no keys:
  for `signs` they are pressed in a large one, which then becomes small.
- **dark, light:** behind the words is the color of the page, so that a picture can be read by itself too.
- **One set for every device:** a phone shows the same pictures, smaller, and they are sharp enough to be enlarged there. 84 columns are a little more than
  the 76 from which on whodo shows the view of a computer: so the letters stay as large as possible. `load` needs 100 for its small graphs.
- **The time** is the same everywhere, also in the guide: every recording begins at 17:20:12. `CLOCK` in `program.py` sets it; it only changes the time zone
  of the demo.

## What does not depend on the program

`end-…` and `word-…` are finished pictures. The cat in `art/` is a figure in three dimensions, drawn once: `cat-….webp` holds its
positions, `cat-….json` tells where each one lies. The typefaces in `art/fonts` are Familjen Grotesk and JetBrains Mono, both under the SIL Open Font License.

On Linux the letters get a hair of outline, because macOS draws them a little stronger. On a Mac nothing is added.
