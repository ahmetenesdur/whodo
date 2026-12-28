import assert from "node:assert/strict";
import { test } from "node:test";
import { type Agent, isFollowed } from "../shared/look.ts";
import { Alerts, sent } from "./alerts.ts";

const need = (id: string, since: number, more: Partial<Agent> = {}): Agent => ({
  id,
  name: id,
  project: "Shop",
  tool: "claude",
  place: "Terminal",
  machine: "",
  kind: "permission",
  since,
  finish: 0,
  dated: true,
  state: "needs",
  doing: "Needs your permission",
  steps: 0,
  steps_done: 0,
  cpu: 0,
  agent: "",
  server: "",
  ...more,
});

/** With one clock for both, unless a test sets them apart. */
function desk(delay: number) {
  const alerts = new Alerts();
  /** Who is told about by a line, and whether it gets through. */
  const told = (at: number, needs: Agent[], unseen: string[] = [], well = true) => {
    alerts.see({ needs, unseen }, at, at, delay);
    return alerts.due(delay).map((alert) => {
      sent(alert, well, at);
      return alert.body;
    });
  };
  return { alerts, told };
}

test("an agent is told about once, after it has waited", () => {
  const { alerts, told } = desk(30);
  const old = need("old", 0);
  assert.deepEqual(told(1000, [old]), []); // it waited before anybody looked
  assert.deepEqual(told(1001, [old, need("new", 1000)]), []);
  assert.deepEqual(told(1029, [old, need("new", 1000)]), []);
  alerts.see({ needs: [old, need("new", 1000)], unseen: [] }, 1031, 1031, 30);
  const [alert] = alerts.due(30);
  assert.deepEqual([alert.title, alert.body], ["Claude Code asks for permission", "new · Terminal"]);
  sent(alert, true, 1031);
  assert.deepEqual(told(1040, [need("new", 1000, { kind: "question", name: "renamed" })]), []); // the same wait
  assert.deepEqual(told(1100, []), []); // answered
  assert.deepEqual([told(1200, [need("new", 1200)]), told(1230, [need("new", 1200)])], [[], ["new · Terminal"]]);
});

test("time alone tells nobody: a line has to say that the agent still waits", () => {
  const { alerts, told } = desk(30);
  told(0, []);
  assert.deepEqual(told(10, [need("a", 10)]), []);
  assert.deepEqual(alerts.due(30), []); // asked again without a new line, however late: whodo may hang
  assert.deepEqual([told(20, []), told(99, [])], [[], []]); // answered in time
});

test("a notification that does not get through is tried again", () => {
  const { told } = desk(0);
  const waits = [need("a", 1)];
  told(0, []);
  assert.deepEqual(
    [told(1, waits, [], false), told(16, waits), told(31, waits), told(99, waits)],
    [["a · Terminal"], [], ["a · Terminal"], []],
  );
});

test("a slow notification is not sent twice, and counts only for its own wait", () => {
  const { alerts, told } = desk(0);
  told(0, []);
  alerts.see({ needs: [need("a", 1)], unseen: [] }, 1, 1, 0);
  const [slow] = alerts.due(0);
  assert.deepEqual(told(99, [need("a", 1)]), []);
  told(100, []); // answered
  alerts.see({ needs: [need("a", 101)], unseen: [] }, 101, 101, 0); // and it asks again
  sent(slow, true, 102);
  assert.deepEqual(told(102, [need("a", 101)]), ["a · Terminal"]);
});

test("without a current line nobody is told about", () => {
  const { alerts, told } = desk(0);
  told(0, []);
  alerts.see({ needs: [need("a", 1)], unseen: [] }, 1, 1, 0);
  alerts.lose();
  assert.deepEqual(alerts.due(0), []);
});

test("a computer that comes back brings only what is new", () => {
  const { told } = desk(0);
  const far = (id: string, since: number, more: Partial<Agent> = {}) =>
    need(id, since, { machine: "dev", place: "a terminal", ...more });
  told(100, [], ["dev", "dev2"]); // both still connecting
  // `a` waited before anybody looked
  assert.deepEqual(told(110, [far("a", 50), far("b", 109)], ["dev2"]), ["b · a terminal on dev"]);
  assert.deepEqual(told(120, [need("here", 120)], ["dev"]), ["here · Terminal"]);
  // `b` was answered there and asks again
  assert.deepEqual(told(130, [far("a", 51), far("b", 125)], ["dev2"]), ["b · a terminal on dev"]);
  // the one here was answered while another computer was away
  assert.deepEqual(told(140, [need("here", 140)], ["dev2"]), ["here · Terminal"]);
  assert.deepEqual(told(160.9, [far("c", 159, { machine: "dev2" })]), ["c · a terminal on dev2"]);
});

test("a server that is called Paseo comes back like any other", () => {
  const { told } = desk(0);
  const far = need("a", 110, { machine: "Paseo", place: "a terminal", dated: false });
  told(100, []);
  assert.deepEqual(told(110, [far]), ["a · a terminal on Paseo"]);
  told(120, [], ["Paseo"]);
  assert.deepEqual(told(130, [{ ...far, since: 130 }]), []);
});

test("a request that cannot be dated is one request", () => {
  const { told } = desk(0);
  const undated = (id: string, since: number) => need(id, since, { machine: "dev", dated: false });
  assert.deepEqual(told(100, [undated("old", 100)]), []); // nobody knows how long it waits
  assert.deepEqual(told(110, [undated("old", 100), undated("a", 110)]), ["a · Terminal on dev"]);
  told(120, [], ["dev"]);
  assert.deepEqual(told(150, [undated("old", 150), undated("a", 150)]), []);
});

test("the next question of the same agent is another wait", () => {
  const { alerts, told } = desk(0);
  told(100, []);
  assert.deepEqual(told(110, [need("a", 110)]), ["a · Terminal"]);
  alerts.see({ needs: [need("a", 114)], unseen: [] }, 115, 115, 0); // answered, and it asks again, all between two lines
  assert.equal(alerts.due(0, false)[0].body, "Terminal"); // without the title
});

test("what happens while whodo does not run", () => {
  const { alerts, told } = desk(0);
  told(100, []);
  told(110, [need("a", 110), need("b", 110)]);
  alerts.lose();
  assert.deepEqual(told(200, [need("a", 111), need("b", 190)]), ["b · Terminal"]); // `b` was answered and asks again
});

test("those that Paseo tells about are no news when it stops", () => {
  const { alerts, told } = desk(0);
  const there = { place: "a Paseo terminal" };
  const all = [need("a", 110, there), need("b", 110), need("c", 110, { ...there, tool: "omp" })];
  told(100, []);
  alerts.see({ needs: all, unseen: [] }, 110, 110, 0);
  alerts.hush(isFollowed);
  assert.deepEqual([told(120, all), told(200, all)], [["b · Terminal", "c · a Paseo terminal"], []]);
});

test("many at once are one notification, twins are two agents", () => {
  const { alerts, told } = desk(0);
  told(0, []);
  alerts.see({ needs: [need("", 1, { name: "a" }), need("", 1, { name: "a" })], unseen: [] }, 1, 1, 0);
  assert.equal(new Set(alerts.due(0).map((alert) => alert.key)).size, 2);
  const many = ["b", "c", "d", "e"].map((id) => need(id, 2));
  alerts.see({ needs: many, unseen: [] }, 2, 2, 0);
  const [all] = alerts.due(0);
  assert.deepEqual([all.title, all.body.slice(0, 27)], ["4 agents need you", "b · Terminal, c · Terminal,"]);
  sent(all, true, 2);
  assert.deepEqual(told(99, many), []);
});

test("without titles many still tell which programs", () => {
  const { alerts, told } = desk(0);
  told(0, []);
  alerts.see({ needs: ["b", "c", "d", "e"].map((id) => need(id, 1)), unseen: [] }, 1, 1, 0);
  assert.equal(alerts.due(0, false)[0].body.slice(0, 35), "Claude Code · Terminal, Claude Code");
});

test("who waits while notifications are off is no news later", () => {
  const { alerts, told } = desk(30);
  told(0, []);
  told(1, [need("a", 1)]);
  alerts.hush();
  assert.deepEqual(told(99, [need("a", 1)]), []);
});

test("a clock that is set changes nothing", () => {
  const alerts = new Alerts();
  const waits = { needs: [need("a", 1e9)], unseen: [] };
  alerts.see({ needs: [], unseen: [] }, 1e9, 0, 30);
  alerts.see(waits, 5e8, 1, 30); // years back
  assert.deepEqual(alerts.due(30), []);
  alerts.see(waits, 5e8 + 30, 31, 30);
  assert.equal(alerts.due(30).length, 1);
});
