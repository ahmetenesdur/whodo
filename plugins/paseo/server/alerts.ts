import { createHash } from "node:crypto";
import { type Line, type Need, asks, toolName, where } from "../shared/look.ts";

/** An agent waits for the user, from when it begins to ask until it is answered. */
interface Wait {
  /** By a clock that nobody sets. */
  began: number;
  /** `sending`: a notification is on its way. */
  state: "new" | "sending" | "told";
  /** When a notification that did not get through may be tried again. */
  again: number;
}

export interface Alert {
  title: string;
  body: string;
  key: string;
  about: Wait[];
}

interface Known {
  id: string;
  need: Need;
  wait: Wait;
  /** It may only be out of sight. */
  away: boolean;
}

/** Seconds until another try; between two lines at most, while an agent waits; and the most to sleep at once. */
const AGAIN = 30;
const LOOK = 20;
const LONGEST = 3600;

/** Who was told about already, and who is still to be told about. All times are seconds. */
export class Alerts {
  private known = new Map<string, Known>();
  /** When the first line came. */
  private start: number | null = null;
  /** When the current line came. Without one nobody knows who still waits. */
  private seen: number | null = null;

  /** A new line. `clock` tells the time of day, `now` only grows. */
  see({ needs, unseen }: Line, clock: number, now: number, delay: number): void {
    const before = this.known;
    const first = this.start === null;
    const start = (this.start ??= now);
    this.known = new Map();
    for (const need of needs) {
      let id = need.id || JSON.stringify([need.machine, need.place, need.tool, need.project, need.name, need.since]);
      while (this.known.has(id)) id += "+"; // two that look the same
      const one = before.get(id);
      // It may have been answered and have asked again between two lines. A date that nobody can tell is no sign of that.
      const same = one && (one.away ? !need.dated || need.since <= one.need.since + 10 : need.since <= one.need.since + 2);
      const age = Math.max(0, Math.floor(clock) - need.since);
      // Those that waited long before anybody looked are no news.
      const old = need.dated ? age > delay && now - age < start : first;
      const wait: Wait = same ? one.wait : { began: now - age, state: old ? "told" : "new", again: 0 };
      this.known.set(id, { id, need, wait, away: false });
    }
    for (const [id, one] of before) {
      if (!this.known.has(id) && unseen.some((what) => hides(what, one.need))) this.known.set(id, { ...one, away: true });
    }
    this.seen = now;
  }

  /** There is no line now, so nobody is told about until the next one. */
  lose(): void {
    this.seen = null;
    for (const one of this.known.values()) one.away = true;
  }

  /** What to tell now, and in how many seconds to ask again. */
  due(now: number, delay: number, titles = true): { alerts: Alert[]; next: number | null } {
    const { seen } = this;
    if (seen === null) return { alerts: [], next: null };
    const left = [...this.known.values()].filter((one) => !one.away && one.wait.state === "new");
    // Not by a line from before: it may have been answered since. whodo before 1.4.3 sends no line without a change.
    const at = ({ wait }: Known) => {
      const time = Math.max(wait.began + delay, wait.again);
      return seen >= time ? time : time + LOOK;
    };
    const due = left.filter((one) => at(one) <= now);
    const later = left.filter((one) => at(one) > now);
    for (const { wait } of due) wait.state = "sending";
    const line = ({ need }: Known) => (titles ? `${need.name || "A session"} · ${where(need)}` : where(need));
    const about = (some: Known[]) => ({ about: some.map((one) => one.wait), key: keyOf(some) });
    const alerts =
      due.length > 3
        ? [
            {
              title: `${due.length} agents need you`,
              body: due.map((one) => (titles ? line(one) : `${toolName(one.need)} · ${line(one)}`)).join(", "),
              ...about(due),
            },
          ]
        : due.map((one) => ({ title: `${toolName(one.need)} ${asks(one.need)}`, body: line(one), ...about([one]) }));
    const next = Math.min(LONGEST, ...later.map((one) => at(one) - now));
    return { alerts, next: later.length > 0 ? Math.max(1, next) : null };
  }

  /** The user is not to be told about these: they are no news later either. */
  hush(which: (need: Need) => boolean = () => true): void {
    for (const { need, wait } of this.known.values()) if (which(need)) wait.state = "told";
  }
}

/** What came of a notification at that time. */
export function sent({ about }: Alert, well: boolean, now: number): void {
  for (const wait of about) {
    if (wait.state === "sending") [wait.state, wait.again] = well ? ["told", 0] : ["new", now + AGAIN];
  }
}

/** Whether an agent may be missing because this cannot be seen: its computer, or its program there. */
function hides(what: string, need: Need): boolean {
  const program = toolName(need);
  return need.machine
    ? [need.machine, `${program} · ${need.machine}`].includes(what)
    : [program, `${program} · here`].includes(what);
}

const keyOf = (some: Known[]) =>
  createHash("sha256")
    .update(JSON.stringify(some.map(({ id, need }) => [id, need.since])))
    .digest("hex")
    .slice(0, 32);
