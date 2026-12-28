import type { PluginSidebarItemProps } from "@getpaseo/plugin/client";
import { SidebarRow } from "@getpaseo/plugin/client/ui";
import type { Look } from "../shared/look.ts";
import cat from "./cat.svg";
import { Windows } from "./street.tsx";
import { useLook, useMarks } from "./use-look.ts";
import { everybody, summary } from "./words.ts";

/** Without a line this must not look like peace. */
const WHY: Record<Look["state"], string> = {
  starting: "",
  seen: "",
  missing: "not installed",
  old: "needs an update",
  newer: "needs an update",
  ended: "not running",
};

/** The row in the sidebar: what matters most, and a small window for everybody, lit where somebody needs the user. */
export function Row({ currentScreen, openScreen }: PluginSidebarItemProps) {
  const { look, error, now } = useLook();
  const { seen } = useMarks(look && now);
  const line = seen && look?.line;
  const about = line ? summary(line, seen) : error !== null ? "not running" : look ? WHY[look.state] : "";
  return (
    <SidebarRow
      icon={{ svg: cat }}
      label={about ? `whodo · ${about}` : "whodo"}
      active={currentScreen?.screenId === "main"}
      onPress={() => openScreen({ screenId: "main" })}
      trailing={line ? <Windows agents={everybody(line).filter((one) => one.state !== "done")} /> : undefined}
    />
  );
}
