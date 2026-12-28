import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmod, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, test } from "node:test";
import { command } from "./start.ts";

let folder = "";
const before = process.env.PATH;

/** `whodo` and `brew` that only write down what they were asked for; the first `failures` calls of brew fail. */
async function programs(failures = 0) {
  const program = (name: string, more = "") =>
    writeFile(join(folder, name), `#!/bin/sh\necho "${name} $*" >> "${folder}/calls"\n${more}\n`).then(() =>
      chmod(join(folder, name), 0o755),
    );
  await program("whodo", 'exit "${WHODO_ENDS:-0}"');
  await program("brew", `[ "$(grep -c brew "${folder}/calls")" -gt ${failures} ]`);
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
async function terminal(state: Parameters<typeof command>[0], keys: string, env = {}) {
  const { command: program, args } = await command(state);
  const { stdout } = spawnSync(program, args, { input: keys, encoding: "utf8", env: { ...process.env, ...env } });
  return stdout;
}

test("whodo itself runs where it can, so that its tab has its name", async () => {
  assert.deepEqual(await command("seen"), { command: join(folder, "whodo"), args: [], isReady: true });
});

test("nothing is installed before Enter is pressed", async () => {
  const shown = await terminal("old", "");
  assert.ok(shown.includes("too old") && shown.includes("$ brew upgrade ahmetenesdur/tap/whodo"), shown);
  assert.deepEqual(await calls(), []);
  await terminal("old", "\n");
  assert.deepEqual(await calls(), ["brew upgrade ahmetenesdur/tap/whodo", "whodo"]);
});

test("what failed can be tried again, and whodo opens only after it went well", async () => {
  await programs(1);
  await terminal("old", "\n");
  assert.deepEqual(await calls(), ["brew upgrade ahmetenesdur/tap/whodo"]);
  await terminal("old", "\n");
  assert.equal((await calls()).at(-1), "whodo");
});

test("without Homebrew it is a download", async () => {
  await rm(join(folder, "brew"));
  const { args } = await command("old");
  // Another folder of this computer may have it.
  if (!args.at(-1)?.startsWith("brew")) assert.match(args.at(-1) ?? "", /latest\/download\/whodo-\w+-\w+\.tar\.gz/);
});
