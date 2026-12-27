import assert from "node:assert/strict";
import { test } from "node:test";
import { type Line, type Need, isFollowed, outside } from "../shared/look.ts";
import { Alerts, sent } from "./alerts.ts";

const need = (id: string, since: number, more: Partial<Need> = {}): Need => ({
  id,
  name: id,
  project: "Shop",
  tool: "claude",
  place: "Terminal",
  machine: "",
  kind: "permission",
  since,
  dated: true,
  ...more,
});
const line = (needs: Need[], unseen: string[] = []): Line => ({
  v: 1,
  needs,
  maybe: [],
  working: {},
  unseen,
});

/** With one clock for both, unless a test sets them apart. */
function desk(delay: number) {
  const alerts = new Alerts();
  return {
    alerts,
    see: (at: number, needs: Need[], unseen: string[] = []) => alerts.see(line(needs, unseen), at, at, delay),
    /** Who is told about, and whether it gets through. */
    told: (at: number, well = true) =>
      alerts.due(at, delay).alerts.map((alert) => {
        sent(alert, well, at);
        return alert.body;
      }),
  };
}

test("an agent is told about once, after it has waited", () => {
  const { alerts, see, told } = desk(30);
  see(1000, [need("old", 0)]);
  assert.deepEqual(alerts.due(1000, 30), { alerts: [], next: null }); // it waited before
  see(1001, [need("old", 0), need("new", 1000)]);
  assert.deepEqual(alerts.due(1001, 30), { alerts: [], next: 49 });
  assert.deepEqual(alerts.due(1030, 30).alerts, []); // it may have been answered since the last line
  see(1031, [need("old", 0), need("new", 1000)]);
  const [alert] = alerts.due(1031, 30).alerts;
  assert.deepEqual([alert.title, alert.body], ["Claude Code asks for permission", "new · Terminal"]);
  sent(alert, true, 1031);
  see(1040, [need("new", 1000, { kind: "question", name: "renamed" })]); // the same wait
  assert.deepEqual(told(1099), []);
  see(1100, []); // answered
  see(1200, [need("new", 1200)]);
  assert.deepEqual([told(1201), told(1249), told(1250)], [[], [], ["new · Terminal"]]); // an older whodo says no more
});

test("one that is answered in time is not told about", () => {
  const { see, told } = desk(30);
  see(0, []);
  see(10, [need("a", 10)]);
  see(20, []);
  assert.deepEqual(told(99), []);
});

test("a notification that does not get through is tried again", () => {
  const { see, told } = desk(0);
  see(0, []);
  see(1, [need("a", 1)]);
  assert.deepEqual([told(1, false), told(31), told(51), told(99)], [["a · Terminal"], [], ["a · Terminal"], []]);
});

test("a slow notification is not sent twice, and counts only for its own wait", () => {
  const { alerts, see, told } = desk(0);
  see(0, []);
  see(1, [need("a", 1)]);
  const [slow] = alerts.due(1, 0).alerts;
  assert.deepEqual(told(99), []);
  see(100, []); // answered
  see(101, [need("a", 101)]); // and it asks again
  sent(slow, true, 102);
  assert.deepEqual(told(102), ["a · Terminal"]);
});

test("without a current line nobody is told about", () => {
  const { alerts, see, told } = desk(30);
  see(0, []);
  see(1, [need("a", 1)]);
  alerts.lose();
  assert.deepEqual(told(99), []);
  see(100, []);
  assert.deepEqual(told(199), []);
});

test("a computer that comes back brings only what is new", () => {
  const { see, told } = desk(0);
  const far = (id: string, since: number, more: Partial<Need> = {}) =>
    need(id, since, { machine: "dev", place: "a terminal", ...more });
  see(100, [], ["dev", "dev2"]); // both still connecting
  see(110, [far("a", 50), far("b", 109)], ["dev2"]);
  assert.deepEqual(told(110), ["b · a terminal on dev"]); // `a` waited before anybody looked
  see(120, [need("here", 120)], ["dev"]);
  assert.deepEqual(told(120), ["here · Terminal"]);
  see(130, [far("a", 51), far("b", 125)], ["dev2"]); // `b` was answered there and asks again
  assert.deepEqual(told(130), ["b · a terminal on dev"]);
  see(140, [need("here", 140)], ["dev2"]); // the one here was answered while another computer was away
  assert.deepEqual(told(140), ["here · Terminal"]);
  see(160.9, [far("c", 159, { machine: "dev2" })]);
  assert.deepEqual(told(160.9), ["c · a terminal on dev2"]);
});

test("a request that cannot be dated is one request", () => {
  const { see, told } = desk(0);
  const undated = (id: string, since: number) => need(id, since, { machine: "dev", dated: false });
  see(100, [undated("old", 100)]);
  assert.deepEqual(told(100), []); // nobody knows how long it waits
  see(110, [undated("old", 100), undated("a", 110)]);
  assert.deepEqual(told(110), ["a · Terminal on dev"]);
  see(120, [], ["dev"]);
  see(150, [undated("old", 150), undated("a", 150)]);
  assert.deepEqual(told(150), []);
});

test("the next question of the same agent is another wait", () => {
  const { alerts, see } = desk(0);
  see(100, []);
  see(110, [need("a", 110)]);
  sent(alerts.due(110, 0).alerts[0], true, 110);
  see(115, [need("a", 114)]); // answered, and it asks again, all between two lines
  assert.equal(alerts.due(115, 0, false).alerts[0].body, "Terminal"); // without the title
});

test("what happens while whodo does not run", () => {
  const { alerts, see, told } = desk(0);
  see(100, []);
  see(110, [need("a", 110), need("b", 110)]);
  told(110);
  alerts.lose();
  see(200, [need("a", 111), need("b", 190)]); // `b` was answered and asks again
  assert.deepEqual(told(200), ["b · Terminal"]);
});

test("those that Paseo tells about are no news when it stops", () => {
  const { alerts, see, told } = desk(0);
  see(100, []);
  see(110, [need("a", 110, { place: "a Paseo terminal" }), need("b", 110)]);
  alerts.hush(isFollowed);
  assert.deepEqual([told(110), told(200)], [["b · Terminal"], []]);
});

test("many at once are one notification, twins are two agents", () => {
  const { alerts, see, told } = desk(0);
  see(0, []);
  see(1, [need("", 1, { name: "a" }), need("", 1, { name: "a" })]);
  assert.equal(new Set(alerts.due(1, 0).alerts.map((alert) => alert.key)).size, 2);
  see(
    2,
    ["b", "c", "d", "e"].map((id) => need(id, 2)),
  );
  const [all] = alerts.due(2, 0).alerts;
  assert.deepEqual([all.title, all.body.slice(0, 27)], ["4 agents need you", "b · Terminal, c · Terminal,"]);
  sent(all, true, 2);
  assert.deepEqual(told(99), []);
});

test("without titles many still tell which programs", () => {
  const { alerts, see } = desk(0);
  see(0, []);
  see(
    1,
    ["b", "c", "d", "e"].map((id) => need(id, 1)),
  );
  assert.equal(alerts.due(1, 0, false).alerts[0].body.slice(0, 35), "Claude Code · Terminal, Claude Code");
});

test("who waits while notifications are off is no news later", () => {
  const { alerts, see, told } = desk(30);
  see(0, []);
  see(1, [need("a", 1)]);
  alerts.hush();
  assert.deepEqual(told(99), []);
});

test("a clock that is set changes nothing", () => {
  const alerts = new Alerts();
  alerts.see(line([]), 1e9, 0, 30);
  alerts.see(line([need("a", 1e9)]), 5e8, 1, 30); // years back
  assert.equal(alerts.due(1, 30).next, 50);
  assert.equal(alerts.due(51, 30).alerts.length, 1);
});

test("Paseo tells about its own agents, and if it is set to, about those it follows in its terminals", () => {
  const there = { place: "a Paseo terminal" };
  const needs = [need("a", 1, { place: "Paseo" }), need("b", 1, there), need("c", 1, { ...there, tool: "omp" }), need("d", 1)];
  const all = { ...line(needs, ["Paseo", "Paseo · dev", "dev"]), working: { Paseo: 2, tmux: 1 } };
  const names = (terminals: boolean) => outside(all, terminals).needs.map(({ name }) => name);
  assert.deepEqual(
    [names(false), names(true)],
    [
      ["b", "c", "d"],
      ["c", "d"],
    ],
  );
  assert.deepEqual([outside(all, true).working, outside(all, true).unseen], [{ tmux: 1 }, ["dev"]]);
});
