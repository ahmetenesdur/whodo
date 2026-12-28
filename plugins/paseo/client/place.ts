import {
  type PluginClientContext,
  PluginWorkspaceUnavailableError,
  openExternalUrl,
  useWorkspaceLayout,
  useWorkspaces,
} from "@getpaseo/plugin/client";
import { useEffect, useRef, useSyncExternalStore } from "react";
import { start } from "../shared/light.ts";

/** What whodo's workspace has in its metadata, so that it is found again. There may be two if two devices made it at once: the first one counts. */
const MARK = "whodo.place";
const isPlace = (one: { metadata?: Readonly<Record<string, unknown>> }) => one.metadata?.[MARK] === true;

/** What a terminal sends when the user turns to it. */
const LOOK = "\x1b[I";

/** What Paseo has on a computer, where it runs in a browser. A phone has none of it, and its own way back. */
const browser = globalThis as unknown as {
  location?: { pathname?: string };
  navigation?: Record<"addEventListener" | "removeEventListener", (type: string, listener: () => void) => void>;
};
const isAt = (workspace: string) => Boolean(browser.location?.pathname?.endsWith(`/${workspace}`));
const subscribe = (tell: () => void) => {
  browser.navigation?.addEventListener("currententrychange", tell);
  return () => browser.navigation?.removeEventListener("currententrychange", tell);
};

/** Paseo itself follows such a link. */
const go = (path: string) => openExternalUrl(`paseo:/${path}`);

/** Where the user was before whodo was opened. */
let before: string | undefined;
const leave = () => void (before && go(before));

let opening: Promise<void> | undefined;

/**
 * Shows whodo in the one place it has in this Paseo: a workspace that is not in the list, with a terminal that whodo runs in.
 * It stays there until the user quits it.
 */
export function open(client: PluginClientContext): Promise<void> {
  opening ??= show(client).finally(() => (opening = undefined));
  return opening;
}

async function show(client: PluginClientContext): Promise<void> {
  const { workspaces, terminals } = client.paseo;
  const [{ host, isReady, ...run }, { entries }] = await Promise.all([
    client.rpc(start, {}),
    workspaces.list({ filter: { includeBackground: true } }),
  ]);
  const [known] = entries.filter(isPlace).sort((a, b) => (a.id < b.id ? -1 : 1));
  const place = known
    ? workspaces.ref(known)
    : await workspaces.create({
        source: { kind: "managed_directory" },
        title: "whodo",
        background: true,
        metadata: { [MARK]: true },
      });
  const [running] = (await place.terminals.list()).entries;
  // Not every app tells a terminal that the user looks at it, and whodo has to know: what finished is no news any more.
  if (running && isReady) terminals.ref(running).write(LOOK);
  const { id } = running ?? (await place.terminals.create({ name: "whodo", ...run }));
  // A new workspace takes a moment to arrive in this app, as all of them do when a notification has just started it.
  for (let left = 100; ; left -= 1) {
    try {
      client.workspaceLayout(place.id).open({ panelId: "paseo/terminal", params: { terminalId: id } });
      break;
    } catch (error) {
      if (left === 0 || !(error instanceof PluginWorkspaceUnavailableError)) throw error;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }
  if (!isAt(place.id)) before = browser.location?.pathname;
  await go(`/h/${host}/workspace/${place.id}`);
}

/** Whether whodo is what this window shows, and the way back to where the user was. That one is taken when whodo ends, too. */
export function usePlace(host: string): { isShown: boolean; leave: () => void } {
  const [place] = useWorkspaces({ hosts: [host], where: isPlace, orderBy: "id" });
  const isHere = () => place !== undefined && isAt(place.id);
  const isShown = useSyncExternalStore(subscribe, isHere);
  const isRunning = useWorkspaceLayout(place?.id ?? "", (state) => state.tabs.some((tab) => tab.panelId === "paseo/terminal"));
  const wasRunning = useRef(false);
  useEffect(() => {
    if (wasRunning.current && !isRunning && isHere()) leave();
    wasRunning.current = isRunning;
  }, [isRunning]);
  return { isShown, leave };
}
