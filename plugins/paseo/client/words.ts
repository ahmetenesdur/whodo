import type { Light } from "../shared/light.ts";

/** What matters most, in a few words; nothing while nobody needs the user. */
export function about(light: Light | null): string {
  if (!light) return "cannot see everyone";
  const { state, needs, maybe, stuck, unfinished, finished, blind } = light;
  if (state === "missing") return "not installed";
  if (state === "old") return "needs an update";
  if (state === "newer") return "this plugin needs an update";
  if (needs > 0) return needs === 1 ? "1 needs you" : `${needs} need you`;
  if (maybe > 0) return `${maybe} may need you`;
  if (blind) return "cannot see everyone";
  if (stuck > 0) return `${stuck} may be stuck`;
  if (unfinished > 0) return `${unfinished} left unfinished`;
  return finished > 0 ? `${finished} finished` : "";
}

/** The window: lit where somebody needs the user, and with the eyes of the cat only where it is sure that nobody does. */
export function sign(light: Light | null | undefined): "lit" | "eyes" | "dark" {
  if (light && light.needs > 0) return "lit";
  const isCalm = light?.state === "seen" && light.maybe + light.stuck === 0 && !light.blind;
  return isCalm ? "eyes" : "dark";
}

const LINKED = /^\/(h\/[^/]+\/(workspace|agent)\/[^/]+|sessions|schedules|open-project|new)$/;
const SETTINGS = /^\/settings\/(general|hosts|appearance|sidebar|chat|shortcuts|notifications|about)$/;

/** The page, if Paseo follows a link to it; of the settings else the first one. The page of a plugin is none of them. */
export function linked(page = ""): string | undefined {
  if (LINKED.test(page) || SETTINGS.test(page)) return page;
  return page.startsWith("/settings") ? "/settings" : undefined;
}
