import assert from "node:assert/strict";
import { test } from "node:test";
import { type Look, line, lightOf } from "../server/line.ts";
import { about, linked, sign } from "./words.ts";

const agent = { name: "a", project: "Shop", tool: "claude", place: "Paseo", machine: "", kind: "", since: 0 };
const [work, stuck] = [{ state: "working" }, { state: "stuck" }];
const done = (fresh: boolean) => ({ state: "done", fresh });

/** What the row says for a line of whodo: the words, the sign and how many windows, lit and dark. */
const row = (more: object) => {
  const all = line.parse({ v: 1, needs: [], maybe: [], rest: [], working: {}, unseen: [], ...more });
  const light = lightOf({ state: "seen", why: "", line: all });
  const lit = light.windows.filter(Boolean).length;
  return [about(light), sign(light), lit, light.windows.length - lit];
};

test("the row tells what matters most, and shows peace only where it is sure", () => {
  const all = { needs: [agent], maybe: [agent], unseen: ["dev"], rest: [work, stuck, done(true), done(false)] };
  assert.deepEqual(
    [
      row(all),
      row({ ...all, needs: [agent, agent] }),
      row({ ...all, needs: [] }),
      row({ ...all, needs: [], maybe: [] }),
      row({ rest: all.rest }),
      row({ rest: [work, done(true), { ...done(true), left: 2 }, { ...done(false), left: 1 }] }),
      row({ rest: [work, done(true), done(false)] }),
      row({ rest: [work, done(false)] }),
      row({}),
    ],
    [
      ["1 needs you", "lit", 1, 3],
      ["2 need you", "lit", 2, 3],
      ["1 may need you", "dark", 0, 3],
      ["cannot see everyone", "dark", 0, 2],
      ["1 may be stuck", "dark", 0, 2],
      ["1 left unfinished", "eyes", 0, 1],
      ["1 finished", "eyes", 0, 1],
      ["", "eyes", 0, 1],
      ["", "eyes", 0, 0],
    ],
  );
});

test("there are six windows at most, and whoever needs the user has one", () => {
  assert.deepEqual(row({ needs: [agent], rest: Array(20).fill(work) }).slice(2), [1, 5]);
  assert.deepEqual(row({ needs: Array(9).fill(agent), rest: [work] }), ["9 need you", "lit", 6, 0]);
});

test("whodo before 1.5 tells only how many are at work", () => {
  assert.deepEqual(row({ rest: undefined, working: { Paseo: 2, tmux: 1 } }), ["", "eyes", 0, 3]);
});

test("without whodo the row does not look like peace", () => {
  const say = (state: Look["state"]) => {
    const light = lightOf({ state, why: "", line: null });
    return [about(light), sign(light)];
  };
  assert.deepEqual(
    [say("missing"), say("old"), say("newer"), say("ended"), say("starting"), [about(null), sign(null)]],
    [
      ["not installed", "dark"],
      ["needs an update", "dark"],
      ["this plugin needs an update", "dark"],
      ["cannot see everyone", "dark"],
      ["", "dark"],
      ["cannot see everyone", "dark"],
    ],
  );
});

test("the way back leads only to pages that a link opens", () => {
  const pages = ["/h/srv_1/workspace/wks_2", "/h/srv_1/agent/a", "/sessions", "/new", "/settings/appearance", "/settings"];
  assert.deepEqual(pages.map(linked), pages);
  assert.equal(linked("/settings/hosts/srv_1/daemon"), "/settings");
  for (const page of [undefined, "/", "/h/srv_1", "/h/srv_1/settings", "/h/srv_1/plugin/board/surface/main", "/h/s/workspace/w/x"])
    assert.equal(linked(page), undefined, page);
});
