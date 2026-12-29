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

**Wide** (`whodo-dark.webp`, `whodo-light.webp`): 110 columns, 38 lines, 18.6 seconds, 838 px wide, twice as sharp.

| Second | Key | What happens | The words above |
|---|---|---|---|
| 0 | | nothing for a moment; the cat's tail moves once | Who is waiting for me? |
| 2.6 | `a` | whodo shows the command and asks | |
| 4.2 | `y` | allowed: the light goes out, in the program and on the cat | |
| 5.9 | `o` | the overview, where the last question is read | What is finished? |
| 9.0 | `o` | back to the list: all dark | Nobody is waiting. |
| 11.0 | `w` | before you go: nothing keeps this Mac awake | Can I go? |
| 14.3 | `Esc` | the user does what the page says | $ caffeinate -i |
| 15.5 | `w` | the same page again: you can go; the cat dozes off | Now I can. |
| 18.6 | | from the beginning | |

**Narrow** (`whodo-narrow.webp`): 44 columns, 37 lines, 13.2 seconds, 328 px wide, three times as sharp. The same without the overview: `a` at 2.2, `y` at 4.0,
`w` at 6.0, `Esc` at 9.4 and `w` at 10.4.

In the demo the page before leaving says at first that nothing keeps the Mac awake, and from the second time on that `caffeinate` does.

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
