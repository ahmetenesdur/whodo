import type { PluginClientContext } from "@getpaseo/plugin/client";
import cat from "./client/cat.svg";
import { placeOf } from "./client/place.ts";
import { rowOf } from "./client/row.tsx";
import { Settings } from "./client/settings.tsx";

export default function contribute(client: PluginClientContext) {
  const place = placeOf(client);
  client.addSidebarHeaderItem({ id: "main", title: "whodo", Component: rowOf(place) });
  client.addSettingsScreen({ id: "alerts", title: "Notifications", icon: { svg: cat }, Component: Settings });
  client.addAction({ id: "open", title: "Open whodo", icon: { svg: cat }, context: "global", run: place.open });
  client.addCommandCenterItem({ id: "open", action: "open", keywords: ["agents", "who needs me"] });
  client.onNotificationOpen(place.open);
  return () => {};
}
