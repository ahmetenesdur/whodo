import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import type { PluginServerContext } from "@getpaseo/plugin/server";
import { type Alert, Alerts, sent } from "./server/alerts.ts";
import { type Look, isFollowed, isOutside, lightOf } from "./server/line.ts";
import { command } from "./server/start.ts";
import { Watch } from "./server/watch.ts";
import { type Light, lights, settings, start } from "./shared/light.ts";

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
  const listeners = new Set<(light: Light) => void>();
  const alerts = new Alerts();
  const chosen = server.registerSettings(settings);
  // Silent until it is known that the user wants to be told.
  let wants = { alerts: false, wait: 30, titles: false };
  let terminals = false;
  let watch: Watch | undefined;
  let seen: Look = { state: "starting", why: "", line: null };
  let over = false;

  const send = async (alert: Alert) => {
    const { title, body, key } = alert;
    let well = false;
    try {
      const { status } = await server.notifications.send({ title, body, key }); // a tap on it opens whodo
      well = status !== "rate_limited";
    } catch (error) {
      console.error("not told:", error);
    }
    sent(alert, well, now());
  };
  const check = () => {
    if (terminals) alerts.hush(isFollowed); // Paseo tells
    if (!wants.alerts) return alerts.hush();
    for (const alert of alerts.due(wants.wait, wants.titles)) void send(alert);
  };
  const hear = (look: Look) => {
    if (over) return;
    const { line } = look;
    if (line) alerts.see({ needs: line.needs.filter(isOutside), unseen: line.unseen }, clock(), now(), wants.wait);
    else alerts.lose();
    if (look.state === "ended" && look.why !== seen.why) console.error("whodo ended:", look.why);
    check();
    const [before, light] = [lightOf(seen), lightOf(look)];
    seen = look;
    if (!isDeepStrictEqual(light, before)) for (const listener of listeners) listener(light);
  };

  let saved = false;
  const unsubscribe = chosen.subscribe((state) => {
    if (state.status !== "ready") return;
    saved = true;
    wants = { ...state.values, wait: Number(state.values.wait) };
    check();
  });
  const begin = async () => {
    terminals = await tellsOfTerminals();
    const state = await chosen.read();
    if (state.status === "ready" && !saved) wants = { ...state.values, wait: Number(state.values.wait) };
  };
  // The first line has to meet what the user chose.
  void begin()
    .catch((error: unknown) => console.error("settings:", error))
    .finally(() => {
      if (!over) watch = new Watch(hear);
    });
  // Paseo does not tell when its own setting changes.
  const again = setInterval(async () => {
    terminals = await tellsOfTerminals();
  }, 30_000);

  server.handle(lights, (_, { push }) => {
    const listener = (light: Light) => {
      push(light).catch(() => listeners.delete(listener)); // it has gone
    };
    listeners.add(listener);
    watch?.retry(); // someone looks, perhaps right after installing whodo
    listener(lightOf(seen));
    return () => void listeners.delete(listener);
  });
  server.handle(start, async (_, { paseo }) => {
    const [{ self }, terminal] = await Promise.all([paseo.hosts.list(), command(seen.state)]);
    return { host: self.serverId, ...terminal };
  });

  return () => {
    over = true;
    clearInterval(again);
    unsubscribe();
    watch?.stop();
  };
}
