import { z } from "zod";
import { type Light, NOTHING } from "../shared/light.ts";

/** An agent, as far as this plugin needs it. */
const agent = z.object({
  /** The same for the same agent; whodo before 1.4.2 tells none. */
  id: z.string().default(""),
  /** Its title, or its project if it has none. */
  name: z.string(),
  project: z.string(),
  /** `claude`, `codex`, `opencode`, `omp`, … */
  tool: z.string(),
  /** Where it is answered: `Paseo`, `Terminal`, `tmux`, … */
  place: z.string(),
  /** Empty for this computer. */
  machine: z.string(),
  /** `permission`, `question` or empty. */
  kind: z.string(),
  /** Unix seconds: since when it needs the user, or when it finished. */
  since: z.number(),
  /** Whether the agent itself tells since when; otherwise that is when whodo saw it first. */
  dated: z.boolean().default(true),
});
export type Agent = z.infer<typeof agent>;

/** A line of `whodo --watch`. */
export const line = z.object({
  v: z.literal(1),
  needs: z.array(agent),
  /** Those that may need the user. */
  maybe: z.array(agent),
  /** Everybody else; whodo before 1.5 does not tell. `fresh`: finished since the user looked; told since 1.6. `left`: how much
   * it has left undone of its own to-do list; told since 1.13. */
  rest: z.array(z.object({ state: z.string(), fresh: z.boolean().default(false), left: z.number().default(0) })).optional(),
  /** How many are at work, by place. */
  working: z.record(z.string(), z.number()),
  /** What cannot be seen now, so that its agents may be missing. */
  unseen: z.array(z.string()),
});
export type Line = z.infer<typeof line>;

/** What whodo said last, or why it says nothing. */
export interface Look {
  state: Light["state"];
  /** What it said when it ended. */
  why: string;
  line: Line | null;
}

/** As many windows as there is room for. */
const MOST = 6;

export function lightOf({ state, line }: Look): Light {
  if (!line) return { state, ...NOTHING, blind: state === "ended" };
  const count = (is: (one: { state: string; fresh: boolean; left: number }) => boolean) => (line.rest ?? []).filter(is).length;
  const busy = line.rest
    ? count((one) => one.state !== "done")
    : Object.values(line.working).reduce((sum, count) => sum + count, 0);
  const [needs, maybe] = [line.needs.length, line.maybe.length];
  return {
    state,
    needs,
    maybe,
    stuck: count((one) => one.state === "stuck"),
    unfinished: count((one) => one.fresh && one.left > 0),
    finished: count((one) => one.fresh && one.left === 0),
    blind: line.unseen.length > 0,
    windows: Array.from({ length: Math.min(MOST, needs + maybe + busy) }, (_, i) => i < needs),
  };
}

/** The programs whose state Paseo follows in its terminals, if it is set to. */
const FOLLOWED = ["claude", "codex"];

export const isFollowed = (one: Agent) => one.place === "a Paseo terminal" && FOLLOWED.includes(one.tool);

/** Paseo tells about its own agents itself. */
export const isOutside = (one: Agent) => one.place !== "Paseo";

const TOOLS: Record<string, string> = { claude: "Claude Code", codex: "Codex", opencode: "OpenCode" };

export const toolName = (one: Agent) => TOOLS[one.tool] ?? one.tool;

export const asks = (one: Agent) =>
  one.kind === "permission" ? "asks for permission" : one.kind === "question" ? "asks a question" : "needs you";

export const where = (one: Agent) => (one.machine ? `${one.place} on ${one.machine}` : one.place);
