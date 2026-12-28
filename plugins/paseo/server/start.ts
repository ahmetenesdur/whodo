import { machine, type } from "node:os";
import type { Light } from "../shared/light.ts";
import { find, searched } from "./programs.ts";

const LATEST = "https://github.com/ahmetenesdur/whodo/releases/latest/download";

/** Runs whodo, after what is offered first: that is done when the user presses Enter there. If whodo cannot run, what it said stays. */
const SCRIPT = `export PATH="$PATH:$1"
printf '\\033]2;whodo\\007'
while [ -n "$4" ]; do
  printf '\\033[1m%s\\033[0m\\n\\033[2m%s\\033[0m\\n\\n$ %s' "$2" "$3" "$4"
  read -r _ || exit
  eval "$4" && break
  echo
done
whodo || read -r _`;

/** How whodo gets there. Nobody but the user does that. */
async function offer(isOld: boolean): Promise<string[]> {
  const archive = `${LATEST}/whodo-${type()}-${machine()}.tar.gz`;
  return [
    isOld ? "whodo on this computer is too old for this plugin." : "whodo is not on this computer yet.",
    `Press Enter to ${isOld ? "update" : "install"} it and open it, or close this tab.`,
    (await find("brew"))
      ? `brew ${isOld ? "upgrade" : "install"} ahmetenesdur/tap/whodo`
      : `mkdir -p ~/.local/bin && curl -fsSL ${archive} | tar -xzf - -C ~/.local/bin whodo`,
  ];
}

/** What whodo's terminal runs. `state`: how its look at the agents goes. */
export async function command(state: Light["state"]) {
  const whodo = await find("whodo");
  if (whodo && state !== "old" && state !== "ended") return { command: whodo, args: [], isReady: true };
  const first = whodo && state === "ended" ? [] : await offer(whodo !== null);
  return { command: "/bin/sh", args: ["-c", SCRIPT, "whodo", searched(), ...first], isReady: false };
}
