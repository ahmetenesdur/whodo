import assert from "node:assert/strict";
import { chmod, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, mock, test } from "node:test";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server.ts";
import type { Look } from "../shared/look.ts";

/** The plugin with a `whodo` that prints what a test wants it to, and then keeps quiet. */
let folder = "";
let stop = () => {};
const before = { ...process.env };

beforeEach(async () => {
  folder = await mkdtemp(join(tmpdir(), "whodo-plugin-"));
  process.env.PATH = `${folder}:/bin:/usr/bin`;
  process.env.PASEO_HOME = folder;
});

afterEach(async () => {
  stop();
  mock.timers.reset();
  process.env = { ...before };
  await rm(folder, { recursive: true });
});

async function start(...lines: object[]) {
  await writeFile(
    join(folder, "whodo"),
    `#!/bin/sh\ncd "${folder}"\ncat lines\nwhile [ ! -e more ]; do sleep 0.02; done\ncat more\nexec sleep 60\n`,
  );
  await chmod(join(folder, "whodo"), 0o755);
  await writeFile(join(folder, "lines"), lines.map((one) => `${JSON.stringify(one)}\n`).join(""));
  const told: string[] = [];
  const looks: Look[] = [];
  const waiting = new Set<() => void>();
  const wake = () => waiting.forEach((check) => check());
  const server = {
    registerSettings: () => ({
      subscribe: () => () => {},
      read: async () => ({ status: "ready", values: { alerts: true, wait: "0", titles: true } }),
    }),
    notifications: {
      send: async ({ body }: { body: string }) => {
        told.push(body);
        wake();
        return { status: "sent" };
      },
    },
    handle: (_: unknown, handler: (input: object, to: { push: (look: Look) => Promise<void> }) => void) =>
      handler({}, { push: async (look) => void (looks.push(look), wake()) }),
  };
  stop = contribute(server as unknown as PluginServerContext) as () => void;
  const until = (done: () => boolean) =>
    new Promise<void>((resolve) => {
      const check = () => {
        if (!done()) return;
        waiting.delete(check);
        resolve();
      };
      waiting.add(check);
      check();
    });
  const say = async (one: object) => {
    await writeFile(join(folder, "next"), `${JSON.stringify(one)}\n`);
    await rename(join(folder, "next"), join(folder, "more"));
  };
  return { told, looks, until, say };
}

const agent = (id: string, since: number, more: object = {}) => ({
  id,
  name: id,
  project: "Shop",
  tool: "claude",
  place: "Terminal",
  machine: "",
  kind: "question",
  since,
  dated: true,
  ...more,
});
const now = Math.floor(Date.now() / 1000);
const quiet = { v: 1, needs: [], maybe: [], working: { Paseo: 2 }, unseen: [] };

test("everybody is on the screen, and only those outside Paseo are told about", { timeout: 5000 }, async () => {
  const needs = [agent("own", now + 5, { place: "Paseo" }), agent("far", now + 5, { machine: "Paseo" })];
  const { told, looks, until } = await start(quiet, { ...quiet, needs, rest: [], unseen: ["Paseo"] });
  await until(() => told.length > 0 && looks.at(-1)?.line?.needs.length === 2);
  assert.deepEqual(told, ["far · Terminal on Paseo"]);
  // Paseo, or a server of that name: whichever it is, it is told.
  assert.deepEqual(looks.at(-1)?.line?.unseen, ["Paseo"]);
});

test("the screens hear a thing once, and the time now and then", { timeout: 5000 }, async () => {
  mock.timers.enable({ apis: ["Date"], now: 1e12 });
  const same = { ...quiet, rest: [] };
  const { looks, until, say } = await start(same, same, { ...same, older: 1 });
  await until(() => looks.at(-1)?.line?.older === 1);
  assert.deepEqual(
    looks.map(({ line }) => line?.older),
    [undefined, 0, 1],
  );
  mock.timers.tick(300_000);
  await say({ ...same, older: 1 });
  await until(() => looks.length === 4);
  assert.equal(looks[3].now - looks[2].now, 300);
});

test("whodo before 1.5 is understood, and may keep quiet", { timeout: 5000 }, async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { looks, until } = await start({ ...quiet, needs: [agent("a", now)] });
  await until(() => looks.at(-1)?.state === "seen");
  const line = looks.at(-1)?.line;
  assert.deepEqual([line?.rest, line?.needs[0].state, line?.working], [undefined, "needs", { Paseo: 2 }]);
  mock.timers.tick(600_000);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.equal(looks.at(-1)?.state, "seen");
});

test("a whodo that hangs does not look alive", { timeout: 5000 }, async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { looks, until, say } = await start({ ...quiet, rest: [] });
  await until(() => looks.at(-1)?.state === "seen");
  mock.timers.tick(29_000);
  await say({ ...quiet, rest: [], older: 1 });
  await until(() => looks.at(-1)?.line?.older === 1);
  // The next line may take a minute, the longest pause between two looks and a slow look.
  mock.timers.tick(110_000);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.equal(looks.at(-1)?.state, "seen");
  mock.timers.tick(60_000);
  await until(() => looks.at(-1)?.state === "ended");
  assert.deepEqual([looks.at(-1)?.line, looks.at(-1)?.why], [null, "It says nothing."]);
});
