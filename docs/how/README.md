# How the pictures of the README are made

Every picture shows the real program. `make.py` starts `whodo --demo` in a tmux of its own, presses the keys at exact seconds, and draws what
the program shows with your own `docs/screenshot.py`. So after a change of the program you only run it again.

```sh
cargo build --release
pip3 install pillow numpy
python3 docs/how/make.py
```

This makes everything and takes about five minutes. For less, name what you want: `docs/how/make.py moving` is the moving picture at the top with its
stills, `docs/how/make.py finished cost` only these parts, and `--only light` one version of them.

It needs tmux, Google Chrome (or `CHROME=path`) and Python 3.9 or later. Put this folder anywhere inside the repository, or name the repository with
`--repo path`. It runs with a home folder of its own, so your settings stay as they are. At the end it says so if a file is too large:
3 MB for the moving picture, 2 MB for the narrow one, 9 MB for all together.

## The moving picture: keys and seconds

The plan stands at the top of `moving.py`. Change it there: keys, seconds, words, sizes.

**Wide** (`whodo-dark.webp`, `whodo-light.webp`): 142 columns, 48 lines, 17.5 seconds, 838 px wide, twice as sharp.

| Second | Key | What happens | The words above |
|---|---|---|---|
| 0 | | nothing for three seconds; the cat's tail moves once | Who is doing what? |
| 3.2, 3.7, 4.2, 4.7 | ↓ | down to *Offline checkout*; its details follow | |
| 6.8 | `o` | the overview | What is finished? |
| 10.2 | `o` | back to the list | |
| 10.5 | `s` | sorted by load | What keeps my computer busy? |
| 13.2 | ↑ | back to *Release notes for 2.4* | Who is waiting for me? |
| 13.9 | `a` | whodo shows the command and asks | |
| 15.0 | `y` | allowed: the light goes out, in the program and on the cat | |
| 15.8 | | | Nobody. |
| 17.5 | | from the beginning | |

**Narrow** (`whodo-narrow.webp`): 44 columns, 37 lines, 11.6 seconds, 328 px wide, three times as sharp.

| Second | Key | What happens | The words above |
|---|---|---|---|
| 0 | | the view of a phone, with a light | Who is doing what? |
| 3.0 | `a` | what it asks for, with large buttons | Who is waiting for me? |
| 5.0 | `y` | allowed: the light goes out | from 5.5: Nobody. |
| 8.2 | `o` | the overview | What is finished? |
| 11.6 | | from the beginning | |

If the made-up agents of the demo change, look at two places: four times ↓ has to end on the agent whose details you want to show, and ↑ after `s` has to
lead back to the one that needs you.

`whodo-still.webp` and `whodo-narrow-still.webp` are the first moment, for everybody who has switched movement off.

## The parts

`parts.py` cuts them out of whole screens. It finds the lines by their words and stops if a word is missing.

| Picture | Screen | Keys | Lines |
|---|---|---|---|
| `nobody` | 142 × 48 | `o` `o` `a` `y` | the row of windows, to "All dark. Nobody needs you." |
| `needs-you` | 142 × 48 | | the row of windows, to "… needs you." |
| `away` | 84 × 26 | `o` `o` `a` `y` `w` | from "Not yet: …" to the end of IF YOU CLOSE THE LID |
| `finished` | 96 × 46 | `o` | from FINISHED to the end |
| `trouble` | 96 × 46 | `o` | "Same file", and MAY BE STUCK |
| `cost` | 96 × 46 | `o` | from COST TODAY to the end of LIMITS |
| `busy` | 104 × 46 | `s` | from WORKING to the end of OTHER LOAD |
| `servers` | 104 × 46, `--machines` | | from the top to the end of WORKING |
| `phones` | 44 × 36 | none; `o` `o` `a` `y` | the whole screen, twice |
| `plugins` | | | cut out of `docs/paseo-dark.png`, `paseo-light.png`, `paseo-phone.png` and `docs/tern-dark.png`, `tern-light.png` |

- **dark, light:** nothing is behind the words, so that they stand on the page itself. The widths are chosen so that the letters are 14 to 17 px on the page.
- **narrow:** the same parts from the program's own narrow view (44 columns), on a dark ground of their own. One version is enough for light and dark pages.
- **The time** is the same everywhere: every recording begins at 17:20:12. `CLOCK` in `program.py` sets it; it only changes the time zone of the demo.

## What does not depend on the program

`end-…` and `word-…` are finished pictures. The cat in `art/` is a figure in three dimensions, drawn once: `cat-….webp` holds its
positions, `cat-….json` tells where each one lies. The typefaces in `art/fonts` are Familjen Grotesk and JetBrains Mono, both under the SIL Open Font License.

On Linux the letters get a hair of outline, because macOS draws them a little stronger. On a Mac nothing is added.
