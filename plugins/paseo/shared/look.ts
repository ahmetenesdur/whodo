import { defineSettings, defineSubscription } from "@getpaseo/plugin";
import { z } from "zod";

const need = z.object({
  /** The same for the same agent; whodo before 1.4.2 tells none. */
  id: z.string().default(""),
  /** Its title, or its project if it has none. */
  name: z.string(),
  project: z.string(),
  /** `claude`, `codex`, `omp`, … */
  tool: z.string(),
  /** Where it is answered: `Terminal`, `tmux`, … */
  place: z.string(),
  /** Empty for this computer. */
  machine: z.string(),
  /** `permission`, `question` or empty. */
  kind: z.string(),
  /** Unix seconds. */
  since: z.number(),
  /** Whether the agent itself tells since when; otherwise that is when whodo saw it first. */
  dated: z.boolean().default(true),
});
export type Need = z.infer<typeof need>;

/** A line of `whodo --watch`. */
export const line = z.object({
  v: z.literal(1),
  needs: z.array(need),
  /** Those that may need the user; from outside nobody can be sure. */
  maybe: z.array(need),
  working: z.record(z.string(), z.number()),
  /** What cannot be seen now, so that its agents may be missing. */
  unseen: z.array(z.string()),
});
export type Line = z.infer<typeof line>;

const look = z.object({
  /** Without a line: why there is none. */
  state: z.enum(["starting", "missing", "old", "newer", "ended", "seen"]),
  /** What whodo said when it ended. */
  why: z.string(),
  line: line.nullable(),
  /** The time on this computer; a phone's may differ. */
  now: z.number(),
});
export type Look = z.infer<typeof look>;

/** What whodo sees outside Paseo, now and whenever it changes. Only for the owner, who knows these sessions. */
export const looks = defineSubscription({ name: "whodo.looks", input: z.object({}), event: look });

export const WAITS = ["0", "30", "120", "600"] as const;

export const settings = defineSettings({
  id: "alerts",
  scope: "host",
  version: 1,
  schema: z.object({
    alerts: z.boolean().default(true),
    /** Seconds an agent waits before the user is told. */
    wait: z.enum(WAITS).default("30"),
    /** Whether the title of the session is in it. */
    titles: z.boolean().default(true),
  }),
});

/** The programs whose state Paseo follows in its terminals, if it is set to. */
const FOLLOWED = ["claude", "codex"];

export const isFollowed = (need: Need) => need.place === "a Paseo terminal" && FOLLOWED.includes(need.tool);

/** Without the agents that Paseo itself tells about: its own and, if it is set to, those it follows in its terminals. */
export function outside(all: Line, terminals: boolean): Line {
  const others = (needs: Need[]) => needs.filter((need) => need.place !== "Paseo" && !(terminals && isFollowed(need)));
  const { Paseo: _, ...working } = all.working;
  const unseen = all.unseen.filter((what) => what !== "Paseo" && !what.startsWith("Paseo · "));
  return { ...all, needs: others(all.needs), maybe: others(all.maybe), working, unseen };
}

const TOOLS: Record<string, string> = { claude: "Claude Code", codex: "Codex" };

export const toolName = (need: Need) => TOOLS[need.tool] ?? need.tool;

export const asks = (need: Need) =>
  need.kind === "permission" ? "asks for permission" : need.kind === "question" ? "asks a question" : "needs you";

export const where = (need: Need) => (need.machine ? `${need.place} on ${need.machine}` : need.place);
