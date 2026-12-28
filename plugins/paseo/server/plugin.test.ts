import assert from "node:assert/strict";
import { chmod, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, mock, test } from "node:test";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import contribute from "../index.server.ts";
import { type Light, lights } from "../shared/light.ts";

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
  const seen: Light[] = [];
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
    handle: (what: unknown, handler: (input: object, to: { push: (light: Light) => Promise<void> }) => void) =>
      what === lights && handler({}, { push: async (light) => void (seen.push(light), wake()) }),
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
  return { told, seen, until, say };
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

test("everybody is counted, and only those outside Paseo are told about", { timeout: 5000 }, async () => {
  const needs = [agent("own", now + 5, { place: "Paseo" }), agent("far", now + 5, { machine: "Paseo" })];
  const { told, seen, until } = await start(quiet, { ...quiet, needs, rest: [], unseen: ["Paseo"] });
  await until(() => told.length > 0 && seen.at(-1)?.needs === 2);
  assert.deepEqual(told, ["far · Terminal on Paseo"]);
  assert.equal(seen.at(-1)?.blind, true);
});

test("the row hears only what changes it, and no names", { timeout: 5000 }, async () => {
  const same = { ...quiet, rest: [{ state: "working", name: "Secret plan", cpu: 3 }] };
  const more = { ...quiet, rest: [{ state: "working", name: "Secret plan", cpu: 70 }] };
  const last = { ...quiet, rest: [{ state: "done", name: "Secret plan", fresh: true }] };
  const { seen, until } = await start(same, more, same, last);
  await until(() => seen.at(-1)?.finished === 1);
  assert.deepEqual(
    seen.map(({ state, windows, finished }) => [state, windows.length, finished]),
    [
      ["starting", 0, 0],
      ["seen", 1, 0],
      ["seen", 0, 1],
    ],
  );
  assert.ok(!JSON.stringify(seen).includes("Secret"));
});

test("whodo before 1.5 may keep quiet", { timeout: 5000 }, async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { seen, until } = await start({ ...quiet, needs: [agent("a", now)] });
  await until(() => seen.at(-1)?.state === "seen");
  mock.timers.tick(600_000);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual([seen.at(-1)?.state, seen.at(-1)?.needs], ["seen", 1]);
});

test("an updated whodo takes over", { timeout: 5000 }, async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { seen, until } = await start({ ...quiet, rest: [] });
  await until(() => seen.at(-1)?.state === "seen");
  mock.timers.tick(30_000);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.equal(seen.length, 2); // it is still the same one
  const line = JSON.stringify({ ...quiet, rest: [{ state: "done", fresh: true }] });
  await writeFile(join(folder, "newer"), `#!/bin/sh\necho '${line}'\nexec sleep 60\n`, { mode: 0o755 });
  await rename(join(folder, "newer"), join(folder, "whodo"));
  mock.timers.tick(30_000);
  await until(() => seen.at(-1)?.finished === 1);
});

test("a whodo that hangs does not look alive", { timeout: 5000 }, async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { seen, until, say } = await start({ ...quiet, rest: [] });
  await until(() => seen.at(-1)?.state === "seen");
  mock.timers.tick(29_000);
  await say({ ...quiet, rest: [{ state: "stuck" }] });
  await until(() => seen.at(-1)?.stuck === 1);
  // The next line may take a minute, the longest pause between two looks and a slow look.
  mock.timers.tick(110_000);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.equal(seen.at(-1)?.state, "seen");
  mock.timers.tick(60_000);
  await until(() => seen.at(-1)?.state === "ended");
  assert.deepEqual([seen.at(-1)?.blind, seen.at(-1)?.stuck], [true, 0]);
});
