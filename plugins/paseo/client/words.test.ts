import assert from "node:assert/strict";
import { test } from "node:test";
import { type Marks, line } from "../shared/look.ts";
import { answer, begun, clock, finished, marked, summary } from "./words.ts";

const at = (hour: number, minute = 0, day = 28) => new Date(2026, 11, day, hour, minute).getTime() / 1000;
const NOW = at(12);
const NEW = begun(NOW);

const one = (state: string, id = state, since = 0) => ({
  id,
  name: id,
  project: "Shop",
  tool: "claude",
  place: "Paseo",
  machine: "",
  kind: "",
  since,
  finish: since,
  state,
});
const seen = (rest: object[], more: object = {}) =>
  line.parse({ v: 1, needs: [], maybe: [], rest, working: {}, unseen: [], ...more });
const names = (list: { id: string }[]) => list.map(({ id }) => id);

test("a finished agent stays new until it is marked, and is new again when it finishes again", () => {
  const ends = [one("done", "a", at(9)), one("done", "b", at(11)), one("working")];
  const before = finished(seen(ends), NEW);
  assert.deepEqual([names(before.fresh), before.earlier], [["b", "a"], []]);
  // Opening one of them says nothing about the others.
  const some = marked(NEW, [before.fresh[0]], NOW, false);
  assert.deepEqual([names(finished(seen(ends), some).fresh), some.at], [["a"], 0]);
  const all = marked(some, before.fresh, NOW, true);
  assert.deepEqual(names(finished(seen(ends), all).fresh), []);
  // `c` finished before the mark, but its computer was away: it was never on the list.
  const later = [one("done", "a", at(9)), one("done", "b", at(12, 5)), one("done", "c", at(8))];
  const { fresh, earlier } = finished(seen(later), all);
  assert.deepEqual([names(fresh), names(earlier)], [["b", "c"], ["a"]]);
});

test("the same finish is seen, whatever time it is said to have been", () => {
  const all = marked(NEW, seen([one("done", "a", at(11))]).rest ?? [], NOW, true);
  const moved = { ...one("done", "a", at(11)), since: at(11, 1) }; // its computer's clock was measured again
  const again = { ...one("done", "a", at(11)), finish: at(9) }; // it finished again, and that clock was set back
  assert.deepEqual([names(finished(seen([moved]), all).fresh), names(finished(seen([again]), all).fresh)], [[], ["a"]]);
});

test("the first start draws one line, for good", () => {
  const all = seen([one("done", "new", at(3)), one("done", "old", at(20, 0, 27))]);
  const { fresh, earlier } = finished(all, NEW);
  assert.deepEqual([names(fresh), names(earlier)], [["new"], ["old"]]);
  // One from before that line may come to light later, when there is room for it.
  assert.deepEqual(names(finished(all, marked(NEW, fresh, NOW, true)).fresh), []);
});

test("marks do not grow for ever, and what is marked now is kept", () => {
  const many = Array.from({ length: 300 }, (_, i) => one("done", `/${i}`, at(11) + i));
  const full = marked(NEW, seen(many).rest ?? [], NOW, true);
  const old = one("done", "/old", at(9));
  const { finishes } = marked(full, seen([old]).rest ?? [], NOW, false);
  assert.deepEqual([Object.keys(finishes).length, finishes["/old"], finishes["/299"]], [300, old.finish, undefined]);
});

test("the answer tells the situation first", () => {
  const marks: Marks = { ...NEW, at: at(10, 20) };
  const done = [one("done", "a", at(11)), one("done", "b", at(11)), one("done", "c", at(11))];
  const say = (rest: object[], more?: object, by = marks) => answer(seen(rest, more), by, NOW);
  assert.deepEqual(say(done), ["Nobody is at work", "3 finished since 10:20. Nobody needs you."]);
  assert.deepEqual(say([]), ["Nobody is at work", "Nobody needs you."]);
  assert.deepEqual(say([one("working"), one("waiting"), one("stuck")]), [
    "2 agents at work",
    "1 may be stuck.", // and that may need the user
  ]);
  assert.deepEqual(say([one("working"), ...done], { needs: [one("needs")], maybe: [one("maybe")] }), [
    "1 agent needs you",
    "1 may need you. 1 at work. 3 finished since 10:20.",
  ]);
  assert.deepEqual(say([], { maybe: [one("maybe")] }), ["1 agent may need you", ""]);
  // With a computer out of sight nobody can promise peace.
  assert.deepEqual(say([], { unseen: ["dev"] }), ["Nobody seems to be at work", "Not everything can be seen."]);
  // One from before that time, on a computer that was away.
  assert.equal(say([one("done", "a", at(9))])[1], "1 finished. Nobody needs you.");
  // All that whodo before 1.5 tells.
  assert.deepEqual(answer(line.parse({ v: 1, needs: [], maybe: [], working: { Paseo: 2, tmux: 1 }, unseen: [] }), marks, NOW), [
    "3 agents at work",
    "Nobody needs you.",
  ]);
});

test("the sidebar tells what matters most", () => {
  const all = { needs: [one("needs")], maybe: [one("maybe")], unseen: ["dev"] };
  const rest = [one("done", "a", at(11)), one("working"), one("stuck")];
  const say = (more: object, list = rest) => summary(seen(list, more), NEW);
  assert.deepEqual(
    [
      say(all),
      say({ ...all, needs: [] }),
      say({ unseen: ["dev"] }),
      say({}),
      say({}, rest.slice(0, 2)),
      say({}, [rest[1]]),
      say({}, []),
    ],
    ["1 needs you", "1 may need you", "not all seen", "1 may be stuck", "1 finished", "1 at work", "all quiet"],
  );
});

test("a time is as short as it can be understood", () => {
  assert.deepEqual([clock(at(9, 5), NOW), clock(at(22, 30, 27), NOW), clock(at(9, 0, 3), NOW)], ["09:05", "Sun 22:30", "3 Dec"]);
});
