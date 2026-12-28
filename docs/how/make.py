#!/usr/bin/env python3
"""Make the pictures of the README again, from the real program.

    cargo build --release
    python3 docs/how/make.py                 everything, into docs/readme (about five minutes)
    python3 docs/how/make.py moving          only the moving picture at the top: dark, light, narrow, and its stills
    python3 docs/how/make.py finished cost   only these parts
    python3 docs/how/make.py --only light    only one version of everything

Needs tmux, Google Chrome (or CHROME=path) and Python 3.9 with Pillow and numpy: pip3 install pillow numpy
"""
import argparse
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
sys.dont_write_bytecode = True
import drawing
import moving
from parts import NAMES, Parts

LIMITS = {"whodo-dark.webp": 3000, "whodo-light.webp": 3000, "whodo-narrow.webp": 2000}  # KB
TOGETHER = 9000


def repository():
    """The folder above this one that has a Cargo.toml."""
    folder = os.path.dirname(os.path.abspath(__file__))
    while folder != os.path.dirname(folder):
        if os.path.exists(os.path.join(folder, "Cargo.toml")):
            return folder
        folder = os.path.dirname(folder)
    return "."


def main():
    here = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    here.add_argument("names", nargs="*", help="moving, " + ", ".join(name.replace("_", "-") for name in NAMES))
    here.add_argument("--repo", default=repository(), help="the folder of the repository, if this folder is not inside it")
    here.add_argument("--binary", help="whodo itself, if it is not target/release/whodo")
    here.add_argument("--out", help="where the pictures go, if not into docs/readme")
    here.add_argument("--only", choices=("dark", "light", "narrow"), help="only this version")
    given = here.parse_args()
    binary = given.binary or os.path.join(given.repo, "target", "release", "whodo")
    out = given.out or os.path.join(given.repo, "docs", "readme")
    names = [name.replace("-", "_") for name in given.names] or ["moving", *NAMES]
    wrong = [name for name in names if name != "moving" and name not in NAMES]
    if wrong or not os.path.exists(binary):
        sys.exit("There is no picture called %s." % wrong[0] if wrong else "There is no whodo at %s. Build it first: cargo build --release" % binary)
    drawing.use(given.repo)
    parts = Parts(binary, given.repo, out)
    versions = [given.only] if given.only else ["dark", "light", "narrow"]
    dark = drawing.COLORS["dark"]["page"]

    def done(file, started):
        size = os.path.getsize(file) / 1000
        limit = LIMITS.get(os.path.basename(file))
        print("%-26s %6.0f KB %5.0f s%s" % (os.path.basename(file), size, time.time() - started, "   TOO LARGE" if limit and size > limit else ""), flush=True)

    for name in names:
        for version in versions:
            started = time.time()
            if name != "moving":
                done(getattr(parts, name)(version), started)
                continue
            file = os.path.join(out, "whodo-%s.webp" % version)
            if version == "narrow":
                done(moving.film(binary, moving.NARROW, "dark", file, ground=dark), started)
                done(moving.still(binary, moving.NARROW, "dark", os.path.join(out, "whodo-narrow-still.webp"), ground=dark), started)
            else:
                done(moving.film(binary, moving.WIDE, version, file), started)
                if version == "dark":
                    done(moving.still(binary, moving.WIDE, "dark", os.path.join(out, "whodo-still.webp"), ground=dark), started)
    together = sum(os.path.getsize(os.path.join(out, file)) for file in os.listdir(out)) / 1000
    print("all pictures in %s together: %.1f MB%s" % (out, together / 1000, "   TOO LARGE" if together > TOGETHER else ""))


if __name__ == "__main__":
    main()
