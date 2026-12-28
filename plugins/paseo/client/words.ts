import type { Agent, Line, Marks } from "../shared/look.ts";

const HOUR = 3600;

export const everybody = (line: Line): Agent[] => [...line.needs, ...line.maybe, ...(line.rest ?? [])];

const among = (line: Line, ...states: string[]) => (line.rest ?? []).filter((one) => states.includes(one.state));

export const stuck = (line: Line) => among(line, "stuck");
export const atWork = (line: Line) => among(line, "working", "waiting");

/** Before the plugin was used, a night is as far back as a finish is news. */
export const begun = (now: number): Marks => ({ from: Math.floor(now) - 12 * HOUR, at: 0, finishes: {} });

/** Whoever finished, the last one first: what was not seen on this device yet, and the others. */
export function finished(line: Line, marks: Marks): { fresh: Agent[]; earlier: Agent[] } {
  const all = among(line, "done").sort((a, b) => b.since - a.since);
  const isFresh = (one: Agent) => one.since > marks.from && marks.finishes[one.id] !== one.finish;
  return { fresh: all.filter(isFresh), earlier: all.filter((one) => !isFresh(one)) };
}

/** The same with these marked as seen. `all`: nobody else is left. */
export function marked(marks: Marks, agents: Agent[], now: number, all: boolean): Marks {
  const seen = Object.fromEntries(agents.map((one) => [one.id, one.finish]));
  // Those marked now come first, and stay. An agent that was marked long ago is hardly there any more.
  const kept = Object.entries({ ...seen, ...marks.finishes, ...seen }).slice(0, 300);
  return { from: marks.from, at: all ? Math.floor(now) : marks.at, finishes: Object.fromEntries(kept) };
}

const several = (count: number, one: string, more: string) => `${count} ${count === 1 ? one : more}`;

/** How many are at work; all that whodo before 1.5 tells about them. */
const working = (line: Line) =>
  line.rest ? atWork(line).length : Object.values(line.working).reduce((sum, count) => sum + count, 0);

/** Whether it is sure that nobody needs the user. */
export const isCalm = (line: Line) =>
  line.needs.length + line.maybe.length + line.unseen.length + stuck(line).length === 0;

/** The situation in a few words, and what else there is to know. */
export function answer(line: Line, marks: Marks, now: number): [title: string, about: string] {
  const [needs, maybe, busy, slow] = [line.needs.length, line.maybe.length, working(line), stuck(line).length];
  const { fresh } = finished(line, marks);
  // One that finished before, on a computer that was away, does not belong under that time.
  const since = marks.at > 0 && fresh.every((one) => one.since >= marks.at) ? ` since ${clock(marks.at, now)}` : "";
  const [asked, blind] = [needs + maybe > 0, line.unseen.length > 0];
  const [title, ...about] = [
    needs > 0 && several(needs, "agent needs you", "agents need you"),
    maybe > 0 && (needs > 0 ? `${maybe} may need you` : several(maybe, "agent may need you", "agents may need you")),
    busy > 0 && (asked ? `${busy} at work` : several(busy, "agent at work", "agents at work")),
    !asked && busy === 0 && (blind ? "Nobody seems to be at work" : "Nobody is at work"),
    slow > 0 && `${slow} may be stuck`,
    fresh.length > 0 && `${fresh.length} finished${since}`,
    isCalm(line) && "Nobody needs you",
    blind && "Not everything can be seen",
  ].filter((part) => part !== false);
  return [title, about.map((part) => `${part}.`).join(" ")];
}

/** What matters most, for a row in the sidebar. */
export function summary(line: Line, marks: Marks): string {
  const [needs, maybe, busy] = [line.needs.length, line.maybe.length, working(line)];
  const { fresh } = finished(line, marks);
  const slow = stuck(line).length;
  if (needs > 0) return needs === 1 ? "1 needs you" : `${needs} need you`;
  if (maybe > 0) return `${maybe} may need you`;
  if (line.unseen.length > 0) return "not all seen"; // this must not look like peace
  if (slow > 0) return `${slow} may be stuck`;
  if (fresh.length > 0) return `${fresh.length} finished`;
  return busy > 0 ? `${busy} at work` : "all quiet";
}

export function lasted(since: number, now: number): string {
  const minutes = Math.max(0, Math.floor((now - since) / 60));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  return minutes < 48 * 60 ? `${Math.floor(minutes / 60)} h ago` : `${Math.floor(minutes / 1440)} days ago`;
}

const two = (n: number) => String(n).padStart(2, "0");

/** A time that has passed, as short as it can be understood: `10:20`, `Mon 10:20`, `12 Dec`. */
export function clock(at: number, now: number): string {
  const [then, today] = [new Date(at * 1000), new Date(now * 1000)];
  const time = `${two(then.getHours())}:${two(then.getMinutes())}`;
  if (then.toDateString() === today.toDateString()) return time;
  const [, month] = then.toDateString().split(" ");
  return now - at < 6 * 24 * HOUR ? `${then.toDateString().slice(0, 3)} ${time}` : `${then.getDate()} ${month}`;
}
