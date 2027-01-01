import { defineRpc, defineSettings, defineSubscription } from "@getpaseo/plugin";
import { z } from "zod";

/** What the row in the sidebar tells. Only numbers: names and what the agents do stay on that computer. */
const light = z.object({
  /** `seen`, or why nobody can be seen. */
  state: z.enum(["starting", "missing", "old", "newer", "ended", "seen"]),
  needs: z.number(),
  /** From outside nobody can be sure of these. */
  maybe: z.number(),
  stuck: z.number(),
  /** Stopped since the user looked at whodo last, in whatever window: with something left on its own to-do list, or done. */
  unfinished: z.number(),
  finished: z.number(),
  /** Whether an agent may be missing. */
  blind: z.boolean(),
  /** Whoever has not finished, those that need the user first: `true` where a light is on. */
  windows: z.array(z.boolean()),
});
export type Light = z.infer<typeof light>;

export const NOTHING: Omit<Light, "state"> = { needs: 0, maybe: 0, stuck: 0, unfinished: 0, finished: 0, blind: false, windows: [] };

/** The light, now and whenever it changes. Only for the owner. With another `round` a row listens anew. */
export const lights = defineSubscription({ name: "whodo.lights", input: z.object({ round: z.number() }), event: light });

/** What whodo's terminal has to run on this host. Only for the owner: whodo shows what everybody does. */
export const start = defineRpc({
  name: "whodo.start",
  input: z.object({}),
  output: z.object({
    host: z.string(),
    command: z.string(),
    args: z.array(z.string()),
    /** whodo is there; otherwise the terminal offers to install or update it. */
    isReady: z.boolean(),
  }),
});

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
