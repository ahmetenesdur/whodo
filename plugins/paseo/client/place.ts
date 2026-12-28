import {
  type PluginClientContext,
  PluginWorkspaceUnavailableError,
  openExternalUrl,
  useWorkspaces,
} from "@getpaseo/plugin/client";
import { useEffect, useSyncExternalStore } from "react";
import { start } from "../shared/light.ts";
import { linked } from "./words.ts";

/** What whodo's workspace has in its metadata, so that it is found again. There may be two if two devices made it at once: the first one counts. */
const MARK = "whodo.place";
const isPlace = (one: { metadata?: Readonly<Record<string, unknown>> }) => one.metadata?.[MARK] === true;

/** The name of whodo's terminal, until whodo gives it a title. The user may have opened others beside it, also from a profile named whodo. */
const NAME = "whodo (plugin)";

/** What a terminal sends when the user turns to it. */
const LOOK = "\x1b[I";

/** What Paseo has on a computer, where it runs in a browser. A phone has none of it. */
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

/**
 * The one place whodo has in this Paseo: a workspace that is not in the list, with a terminal that whodo runs in.
 * It stays there until the user quits it.
 */
export function placeOf(client: PluginClientContext) {
  const { workspaces, terminals } = client.paseo;
  /** Where the user was before whodo was opened, if a link leads there. */
  let before: string | undefined;
  let opening: Promise<void> | undefined;
  let followed: string | undefined;

  /** Back to where the user was, or else to the workspace where something happened last. */
  async function leave(host: string): Promise<void> {
    if (before) return go(before);
    const page = browser.location?.pathname;
    const sort = [{ key: "activity_at", direction: "desc" }] as const;
    const [latest] = (await workspaces.list({ sort: [...sort], page: { limit: 1 } })).entries;
    if (browser.location?.pathname !== page) return; // the user has gone elsewhere meanwhile
    return go(latest ? `/h/${host}/workspace/${latest.id}` : "/new");
  }

  /** When whodo ends its tab closes, and the user goes back if this window shows it. */
  function follow(id: string, host: string): void {
    if (followed === id) return;
    followed = id;
    const layout = client.workspaceLayout(id);
    const isOpen = () => layout.get().tabs.some((tab) => tab.panelId === "paseo/terminal");
    let was = isOpen();
    layout.subscribe(() => {
      const is = isOpen();
      if (was && !is && isAt(id)) void leave(host);
      was = is;
    });
  }

  async function find() {
    const found = [];
    for (let cursor: string | undefined; ; ) {
      const { entries, pageInfo } = await workspaces.list({
        filter: { includeBackground: true },
        page: { limit: 200, cursor },
      });
      found.push(...entries.filter(isPlace));
      if (!pageInfo.nextCursor) return found.sort((a, b) => (a.id < b.id ? -1 : 1))[0];
      cursor = pageInfo.nextCursor;
    }
  }

  async function show(): Promise<void> {
    const [{ host, isReady, ...run }, known] = await Promise.all([client.rpc(start, {}), find()]);
    const place = known
      ? workspaces.ref(known)
      : await workspaces.create({
          source: { kind: "managed_directory" },
          title: "whodo",
          background: true,
          metadata: { [MARK]: true },
        });
    const running = (await place.terminals.list()).entries.find(({ name }) => name === NAME);
    const { id } = running ?? (await place.terminals.create({ name: NAME, ...run }));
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
    // Not every app tells a terminal that the user looks at it, and whodo has to know: what finished is no news any more.
    if (running && isReady) terminals.ref(running).write(LOOK);
    follow(place.id, host);
    if (!isAt(place.id)) before = linked(browser.location?.pathname);
    await go(`/h/${host}/workspace/${place.id}`);
  }

  return {
    open(): Promise<void> {
      opening ??= show().finally(() => (opening = undefined));
      return opening;
    },
    leave,
    /** Whether whodo is what this window shows. */
    useShown(host: string): boolean {
      const [place] = useWorkspaces({ hosts: [host], where: isPlace, orderBy: "id" });
      useEffect(() => {
        if (place) follow(place.id, host);
      }, [place?.id]);
      return useSyncExternalStore(subscribe, () => place !== undefined && isAt(place.id));
    },
  };
}
export type Place = ReturnType<typeof placeOf>;
