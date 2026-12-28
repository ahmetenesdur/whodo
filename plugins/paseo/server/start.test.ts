import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmod, mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, test } from "node:test";
import { command } from "./start.ts";

let folder = "";
const before = process.env.PATH;

/** `whodo`, as Homebrew installs it, and `brew`: they only write down what they were asked for. The first `failures` calls of brew fail. */
async function programs(version = "1.6.0", failures = 0) {
  const program = async (name: string, does: string) => {
    await writeFile(join(folder, name), `#!/bin/sh\n${does}\n`);
    await chmod(join(folder, name), 0o755);
  };
  await mkdir(join(folder, "Cellar"), { recursive: true });
  await program("Cellar/whodo", `[ "$1" = --version ] && exec echo "whodo ${version}"\necho whodo >> "${folder}/calls"`);
  await symlink(join(folder, "Cellar/whodo"), join(folder, "whodo")).catch(() => {}); // it is there
  await program("brew", `echo "brew $*" >> "${folder}/calls"\n[ "$(grep -c brew "${folder}/calls")" -gt ${failures} ]`);
}
const calls = () =>
  readFile(join(folder, "calls"), "utf8").then(
    (text) => text.trim().split("\n"),
    () => [],
  );

beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), "whodo-start-"));
  process.env.PATH = `${folder}:/usr/bin:/bin`;
  await programs();
});
afterEach(async () => {
  process.env.PATH = before;
  await rm(folder, { recursive: true });
});

/** The terminal, with these keys pressed in it. */
async function terminal(state: Parameters<typeof command>[0], keys: string) {
  const { command: program, args } = await command(state);
  return spawnSync(program, args, { input: keys, encoding: "utf8" }).stdout;
}

test("whodo itself runs where it can, so that its tab has its name", async () => {
  assert.deepEqual(await command("seen"), { command: join(folder, "whodo"), args: [], isReady: true });
});

test("nothing is installed before Enter is pressed", async () => {
  const shown = await terminal("old", "");
  assert.ok(shown.includes("too old") && shown.includes("$ brew upgrade ahmetenesdur/tap/whodo"), shown);
  assert.deepEqual(await calls(), []);
  for (const answer of ["no\n", "n\n", "q\n\n", "yes please\n"]) await terminal("old", answer);
  assert.deepEqual(await calls(), []);
  await terminal("old", "\n");
  assert.deepEqual(await calls(), ["brew upgrade ahmetenesdur/tap/whodo", "whodo"]);
});

test("a whodo from before 1.6 is updated first", async () => {
  const isReady = async (version: string) => {
    await programs(version);
    return (await command("seen")).isReady;
  };
  assert.deepEqual([await isReady("1.5.0"), await isReady("0.9.9")], [false, false]);
  assert.deepEqual([await isReady("1.6.0"), await isReady("1.10.2"), await isReady("2.0.0")], [true, true, true]);
});

test("an update replaces the whodo that is used", async () => {
  await rm(join(folder, "whodo"));
  await writeFile(join(folder, "whodo"), "#!/bin/sh\necho whodo 1.5.0\n", { mode: 0o755 }); // not from Homebrew
  const { args } = await command("seen");
  assert.ok(args.at(-1)?.endsWith(` && mv '${folder}/.whodo-new'/whodo '${folder}' && rmdir '${folder}/.whodo-new'`), args.at(-1));
  // The download breaks off: the old one stays, and so does the question.
  await writeFile(join(folder, "curl"), "#!/bin/sh\nprintf half\n", { mode: 0o755 });
  const shown = await terminal("seen", "\n");
  assert.ok(shown.split("Press Enter").length === 3, shown);
  assert.match(await readFile(join(folder, "whodo"), "utf8"), /1\.5\.0/);
  // It arrives.
  const made = `mkdir "${folder}/made" && printf '#!/bin/sh\\necho new' > "${folder}/made/whodo" && chmod 755 "${folder}/made/whodo"`;
  await writeFile(join(folder, "curl"), `#!/bin/sh\n${made} && tar -czf - -C "${folder}/made" whodo\n`, { mode: 0o755 });
  assert.ok((await terminal("seen", "\n")).endsWith("new\n"));
  await assert.rejects(readFile(join(folder, ".whodo-new/whodo")));
});

test("a folder is no program", async () => {
  await mkdir(join(folder, "first/whodo"), { recursive: true });
  process.env.PATH = `${folder}/first:${process.env.PATH}`;
  assert.equal((await command("seen")).command, join(folder, "whodo"));
});

test("what failed can be tried again, and whodo opens only after it went well", async () => {
  await programs("1.5.0", 1);
  await terminal("old", "\n");
  assert.deepEqual(await calls(), ["brew upgrade ahmetenesdur/tap/whodo"]);
  await terminal("old", "\n");
  assert.equal((await calls()).at(-1), "whodo");
});

test("without Homebrew it is a download", async () => {
  await Promise.all([rm(join(folder, "brew")), rm(join(folder, "whodo"))]);
  const { args } = await command("old");
  // Another folder of this computer may have it.
  if (!args.at(-1)?.startsWith("brew")) assert.match(args.at(-1) ?? "", /latest\/download\/whodo-\w+-\w+\.tar\.gz/);
});
