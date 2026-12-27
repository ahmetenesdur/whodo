import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { type Alert, Alerts, sent } from "./server/alerts.ts";
import { Watch } from "./server/watch.ts";
import { type Look, inPaseoTerminal, looks, outside, settings } from "./shared/look.ts";

const clock = () => Date.now() / 1000;
const now = () => performance.now() / 1000;

/** Whether Paseo itself tells about the agents in its terminals. */
async function tellsOfTerminals(): Promise<boolean> {
  const file = join(process.env.PASEO_HOME ?? join(homedir(), ".paseo"), "config.json");
  try {
    return JSON.parse(await readFile(file, "utf8")).daemon?.enableTerminalAgentHooks === true;
  } catch {
    return false; // better twice than never
  }
}

export default function contribute(server: PluginServerContext) {
  const listeners = new Set<(look: Look) => void>();
  const alerts = new Alerts();
  const chosen = server.registerSettings(settings);
  // Silent until it is known that the user wants to be told.
  let wants = { alerts: false, wait: 30 };
  let terminals = false;
  let watch: Watch | undefined;
  let seen: Look = { state: "starting", why: "", line: null, now: clock() };
  let timer: NodeJS.Timeout | undefined;
  let over = false;

  const send = async (alert: Alert) => {
    const { title, body, key } = alert;
    let well = false;
    try {
      const { status } = await server.notifications.send({ title, body, key, open: { type: "screen", screenId: "main" } });
      well = status !== "rate_limited";
    } catch (error) {
      console.error("not told:", error);
    }
    sent(alert, well, now());
    if (!well) check(); // for the time of the next try
  };
  const check = () => {
    clearTimeout(timer);
    if (over) return;
    if (!wants.alerts) return alerts.hush();
    const { alerts: due, next } = alerts.due(now(), wants.wait);
    for (const alert of due) void send(alert);
    if (next !== null) timer = setTimeout(check, next * 1000);
  };
  const hear = (look: Look) => {
    if (over) return;
    seen = { ...look, line: look.line && outside(look.line, terminals) };
    if (look.line) alerts.see(outside(look.line, false), clock(), now(), wants.wait);
    else alerts.lose();
    if (terminals) alerts.hush(inPaseoTerminal); // Paseo tells
    check();
    for (const listener of listeners) listener(seen);
  };

  let saved = false;
  const unsubscribe = chosen.subscribe((state) => {
    if (state.status !== "ready") return;
    saved = true;
    wants = { alerts: state.values.alerts, wait: Number(state.values.wait) };
    check();
  });
  const begin = async () => {
    terminals = await tellsOfTerminals();
    const state = await chosen.read();
    if (state.status === "ready" && !saved) wants = { alerts: state.values.alerts, wait: Number(state.values.wait) };
  };
  // The first line has to meet what the user chose.
  void begin()
    .catch((error: unknown) => console.error("settings:", error))
    .finally(() => {
      if (!over) watch = new Watch(hear);
    });
  // Paseo does not tell when its own setting changes.
  const again = setInterval(async () => {
    const own = await tellsOfTerminals();
    if (own === terminals) return;
    terminals = own;
    if (watch) hear({ ...watch.look, now: clock() });
  }, 30_000);

  server.handle(looks, (_, { push }) => {
    const listener = (look: Look) => {
      push(look).catch(() => listeners.delete(listener)); // it has gone
    };
    listeners.add(listener);
    watch?.retry(); // someone looks, perhaps right after installing whodo
    listener({ ...seen, now: clock() });
    return () => void listeners.delete(listener);
  });

  return () => {
    over = true;
    clearTimeout(timer);
    clearInterval(again);
    unsubscribe();
    watch?.stop();
  };
}
