import type { Light } from "../shared/light.ts";

/** What matters most, in a few words; nothing while nobody needs the user. */
export function about(light: Light | null): string {
  if (!light) return "cannot see everyone";
  const { state, needs, maybe, stuck, finished, blind } = light;
  if (state === "missing") return "not installed";
  if (state === "old") return "needs an update";
  if (state === "newer") return "this plugin needs an update";
  if (needs > 0) return needs === 1 ? "1 needs you" : `${needs} need you`;
  if (maybe > 0) return `${maybe} may need you`;
  if (blind) return "cannot see everyone";
  if (stuck > 0) return `${stuck} may be stuck`;
  return finished > 0 ? `${finished} finished` : "";
}

/** The window: lit where somebody needs the user, and with the eyes of the cat only where it is sure that nobody does. */
export function sign(light: Light | null): "lit" | "eyes" | "dark" {
  if (light && light.needs > 0) return "lit";
  const isCalm = light?.state === "seen" && light.maybe + light.stuck === 0 && !light.blind;
  return isCalm ? "eyes" : "dark";
}
