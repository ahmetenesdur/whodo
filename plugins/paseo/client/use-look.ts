import { useSubscription } from "@getpaseo/plugin/client";
import { useEffect, useState } from "react";
import { type Look, looks } from "../shared/look.ts";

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

export function lasted(since: number, now: number): string {
  const minutes = Math.max(0, Math.floor((now - since) / 60));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min`;
  return minutes < 48 * 60 ? `${Math.floor(minutes / 60)} h` : `${Math.floor(minutes / 1440)} days`;
}
