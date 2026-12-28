import { execFile } from "node:child_process";
import { realpath } from "node:fs/promises";
import { homedir, machine, type } from "node:os";
import { dirname, join } from "node:path";
import { promisify } from "node:util";
import type { Light } from "../shared/light.ts";
import { find, searched } from "./programs.ts";

const LATEST = "https://github.com/ahmetenesdur/whodo/releases/latest/download";

/** The first whodo that a phone can use without taps, and that tells what the user has not seen. */
const [MAJOR, MINOR] = [1, 6];

/**
 * Runs whodo, after what is offered first: that is done when the user presses Enter there, and not for any other answer. If
 * whodo cannot run, what it said stays.
 */
const SCRIPT = `export PATH="$1:$PATH"
printf '\\033]2;whodo\\007'
while [ -n "$4" ]; do
  printf '\\033[1m%s\\033[0m\\n\\033[2m%s\\033[0m\\n\\n$ %s' "$2" "$3" "$4"
  read -r answer || exit
  case "$answer" in "" | [yY] | [yY][eE][sS]) ;; *) exit ;; esac
  eval "$4" && break
  echo
done
whodo || read -r _`;

const quoted = (path: string) => `'${path.replaceAll("'", "'\\''")}'`;

/** How whodo gets there, or how the one that is there gets newer. Nobody but the user does that. */
async function offer(old: string | null): Promise<string[]> {
  // Homebrew updates only what it has installed.
  const isBrews = old ? (await realpath(old)).includes("/Cellar/") : (await find("brew")) !== null;
  const folder = quoted(old ? dirname(old) : join(homedir(), ".local/bin"));
  const archive = `${LATEST}/whodo-${type()}-${machine()}.tar.gz`;
  // Half a download must not take the place of the whodo that is there.
  const beside = folder.replace(/'$/, "/.whodo-new'");
  return [
    old ? "whodo on this computer is too old for this plugin." : "whodo is not on this computer yet.",
    `Press Enter to ${old ? "update" : "install"} it and open it, or close this tab.`,
    isBrews
      ? `brew ${old ? "upgrade" : "install"} ahmetenesdur/tap/whodo`
      : `mkdir -p ${beside} && curl -fsSL ${archive} | tar -xzf - -C ${beside} whodo && mv ${beside}/whodo ${folder} && rmdir ${beside}`,
  ];
}

/** Whether it is older than this plugin needs. One that does not even tell is broken, and says so itself. */
async function isOld(whodo: string): Promise<boolean> {
  const told = await promisify(execFile)(whodo, ["--version"], { timeout: 5000 }).catch(() => null);
  const [, major, minor] = /(\d+)\.(\d+)/.exec(told?.stdout ?? "") ?? [];
  return major !== undefined && (Number(major) - MAJOR || Number(minor) - MINOR) < 0;
}

/** What whodo's terminal runs. `state`: how its look at the agents goes. */
export async function command(state: Light["state"]) {
  const whodo = await find("whodo");
  if (!whodo || state === "old" || (await isOld(whodo))) return prepared(await offer(whodo));
  // One that ended may say in its terminal why.
  return state === "ended" ? prepared([]) : { command: whodo, args: [], isReady: true };
}

const prepared = (first: string[]) => ({
  command: "/bin/sh",
  args: ["-c", SCRIPT, "whodo", searched(), ...first],
  isReady: false,
});
