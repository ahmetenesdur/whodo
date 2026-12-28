import { defineSettings, defineSubscription } from "@getpaseo/plugin";
import { z } from "zod";

/** An agent. What has a default is not told by whodo before 1.5. */
const agent = z.object({
  /** The same for the same agent; whodo before 1.4.2 tells none. */
  id: z.string().default(""),
  /** Its title, or its project if it has none. */
  name: z.string(),
  project: z.string(),
  /** `claude`, `codex`, `omp`, … */
  tool: z.string(),
  /** Where it is answered: `Paseo`, `Terminal`, `tmux`, … */
  place: z.string(),
  /** Empty for this computer. */
  machine: z.string(),
  /** `permission`, `question` or empty. */
  kind: z.string(),
  /** Unix seconds: since when it needs the user, or when it finished. */
  since: z.number(),
  /** Which finish this is: the same number until it finishes again. Not to compute with, for a clock may be wrong. */
  finish: z.number().default(0),
  /** Whether the agent itself tells since when; otherwise that is when whodo saw it first. */
  dated: z.boolean().default(true),
  /** `needs`, `maybe`, `working`, `waiting`, `stuck` or `done`. */
  state: z.string(),
  /** What it does, in plain words. */
  doing: z.string().default(""),
  /** Of its own plan; 0 without one. */
  steps: z.number().default(0),
  steps_done: z.number().default(0),
  /** Percent of its whole computer. */
  cpu: z.number().default(0),
  /** What Paseo calls it and the host it is on; empty outside Paseo. */
  agent: z.string().default(""),
  server: z.string().default(""),
});
export type Agent = z.infer<typeof agent>;

const asking = (state: string) => z.array(agent.extend({ state: z.string().default(state) }));

/** A line of `whodo --watch`. */
export const line = z.object({
  v: z.literal(1),
  needs: asking("needs"),
  /** Those that may need the user; from outside nobody can be sure. */
  maybe: asking("maybe"),
  /** Everybody else; whodo before 1.5 does not tell. */
  rest: z.array(agent).optional(),
  /** How many finished before those in `rest`. */
  older: z.number().default(0),
  computers: z
    .array(
      z.object({
        /** Empty for this computer. */
        name: z.string(),
        cpu: z.number(),
        /** What no agent started: a name and percent of the whole computer. */
        others: z.array(z.tuple([z.string(), z.number()])),
      }),
    )
    .default([]),
  /** How many are at work, by place: all that whodo before 1.5 tells about them. */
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

/** What whodo sees, now and whenever it changes. Only for the owner, who knows these sessions. */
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

/** Which finished agents the user has seen on this device. */
export const marks = defineSettings({
  id: "seen",
  scope: "device",
  version: 1,
  schema: z.object({
    /** Who finished before that is no news: a night before the plugin was first used here. 0 until then. */
    from: z.number().default(0),
    /** When all of them were marked last; 0 if never. */
    at: z.number().default(0),
    /** The finish of each one that was seen, the last seen first: if it finishes again, that is news. */
    finishes: z.record(z.string(), z.number()).default({}),
  }),
});
export type Marks = z.infer<typeof marks.schema>;

/** The programs whose state Paseo follows in its terminals, if it is set to. */
const FOLLOWED = ["claude", "codex"];

export const isFollowed = (one: Agent) => one.place === "a Paseo terminal" && FOLLOWED.includes(one.tool);

/** Paseo tells about its own agents itself. */
export const isOutside = (one: Agent) => one.place !== "Paseo";

const TOOLS: Record<string, string> = { claude: "Claude Code", codex: "Codex" };

export const toolName = (one: Agent) => TOOLS[one.tool] ?? one.tool;

export const asks = (one: Agent) =>
  one.kind === "permission" ? "asks for permission" : one.kind === "question" ? "asks a question" : "needs you";

export const where = (one: Agent) => (one.machine ? `${one.place} on ${one.machine}` : one.place);
