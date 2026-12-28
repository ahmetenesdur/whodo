import { access, constants, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";

/** Where programs are installed; a daemon may have been started without the user's PATH. */
const PLACES = [
  join(homedir(), ".local/bin"),
  "/opt/homebrew/bin",
  "/usr/local/bin",
  "/home/linuxbrew/.linuxbrew/bin",
  join(homedir(), ".cargo/bin"),
];

export const searched = () => [process.env.PATH, ...PLACES].filter(Boolean).join(delimiter);

/** Which file a program is, and since when: another one after an update, and nothing while it is not there. */
export async function identity(name: string): Promise<string | null> {
  const path = await find(name);
  const file = path && (await stat(path).catch(() => null));
  return file ? `${file.ino} ${file.mtimeMs}` : null;
}

/** The path of a program, or null if it is not installed. */
export async function find(name: string): Promise<string | null> {
  for (const folder of searched().split(delimiter)) {
    const path = resolve(folder, name); // the terminal starts in another folder
    try {
      await access(path, constants.X_OK);
      if ((await stat(path)).isFile()) return path;
    } catch {
      // It is not there.
    }
  }
  return null;
}
