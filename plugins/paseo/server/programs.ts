import { access, constants } from "node:fs/promises";
import { homedir } from "node:os";
import { delimiter, join } from "node:path";

/** Where programs are installed; a daemon may have been started without the user's PATH. */
const PLACES = [
  join(homedir(), ".local/bin"),
  "/opt/homebrew/bin",
  "/usr/local/bin",
  "/home/linuxbrew/.linuxbrew/bin",
  join(homedir(), ".cargo/bin"),
];

export const searched = () => [process.env.PATH, ...PLACES].filter(Boolean).join(delimiter);

/** The path of a program, or null if it is not installed. */
export async function find(name: string): Promise<string | null> {
  for (const folder of searched().split(delimiter)) {
    const path = join(folder, name);
    const is = await access(path, constants.X_OK).then(
      () => true,
      () => false,
    );
    if (is) return path;
  }
  return null;
}
