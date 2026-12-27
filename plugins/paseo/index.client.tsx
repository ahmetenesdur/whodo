import type { PluginClientContext } from "@getpaseo/plugin/client";
import cat from "./client/cat.svg";
import { Main } from "./client/main.tsx";
import { Row } from "./client/row.tsx";
import { Settings } from "./client/settings.tsx";

export default function contribute(client: PluginClientContext) {
  client.addScreen({ id: "main", title: "whodo", Component: Main });
  client.addSidebarHeaderItem({ id: "main", title: "whodo", Component: Row });
  client.addSettingsScreen({ id: "alerts", title: "Notifications", icon: { svg: cat }, Component: Settings });
  client.addCommandCenterItem({
    id: "open",
    title: "Show agents outside Paseo",
    icon: { svg: cat },
    context: "global",
    onSelect: ({ openScreen }) => openScreen({ screenId: "main" }),
  });
  return () => {};
}
