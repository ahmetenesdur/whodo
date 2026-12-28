import { useSettings, useSubscription } from "@getpaseo/plugin/client";
import { useEffect, useState } from "react";
import { type Agent, type Look, type Marks, looks, marks } from "../shared/look.ts";
import { begun, marked } from "./words.ts";

/** What came last, so that a row or screen that is drawn anew does not begin in the dark. */
let latest: { look: Look; ahead: number; at: number } | null = null;

/** What whodo sees, the error if nobody may tell, and the time on that computer. */
export function useLook(): { look: Look | null; error: string | null; now: number } {
  const [seen, setSeen] = useState(() => (latest && Date.now() - latest.at < 60_000 ? latest : null));
  const [now, setNow] = useState(() => Date.now() / 1000);
  const state = useSubscription(looks, {}, (look) => {
    setNow(Date.now() / 1000);
    latest = { look, ahead: look.now - Date.now() / 1000, at: Date.now() };
    setSeen(latest);
  });
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now() / 1000), 30_000); // "4 min" grows by itself
    return () => clearInterval(timer);
  }, []);
  const lost = state.status === "error" || state.status === "closed";
  const error = state.status === "error" ? state.error.message : state.status === "closed" ? "The connection ended." : null;
  return { look: lost ? null : (seen?.look ?? null), error, now: now + (seen?.ahead ?? 0) };
}

/**
 * What was seen on this device; null until that is known. Only the user marks: nothing is over because it was shown.
 * `now`: null until the time is known.
 */
export function useMarks(now: number | null): {
  seen: Marks | null;
  mark: (agents: Agent[], now: number, all: boolean) => Promise<boolean>;
} {
  const kept = useSettings(marks);
  const known = kept.status === "ready" ? kept.values : null;
  const isNew = known?.from === 0 && now !== null;
  // Written down once, so that whoever finishes from now on stays news for as long as it takes.
  useEffect(() => {
    if (isNew && now !== null && kept.status === "ready") void kept.save(begun(now), kept.revision);
  }, [isNew]);
  const seen = known && known.from > 0 ? known : begun(now ?? 0);
  const mark = async (agents: Agent[], at: number, all: boolean) =>
    "revision" in kept && (await kept.save(marked(seen, agents, at, all), kept.revision));
  return { seen: kept.status === "loading" ? null : seen, mark };
}
