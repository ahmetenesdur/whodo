import type { PluginSidebarItemProps } from "@getpaseo/plugin/client";
import { Icon, SidebarRow } from "@getpaseo/plugin/client/ui";
import { useMemo } from "react";
import { Text } from "react-native";
import cat from "./cat.svg";
import { useLook } from "./use-look.ts";

/** The row in the sidebar. Its cat lights up when somebody outside Paseo needs the user. */
export function Row({ theme, currentScreen, openScreen }: PluginSidebarItemProps) {
  const { look, error } = useLook();
  const line = look?.line;
  const needs = line?.needs.length ?? 0;
  const lit = theme.colors.statusWarning;
  const Lit = useMemo(
    () =>
      ({ size }: { size: number }) => <Icon icon={{ svg: cat }} size={size} color={lit} />,
    [lit],
  );
  // Without a line, or with a machine away, this must not look like peace.
  const unknown = error !== null || (look !== null && look.state !== "starting" && !line) || (line?.unseen.length ?? 0) > 0;
  const mark = [needs > 0 ? String(needs) : "", unknown ? "?" : ""].filter(Boolean).join(" ");
  const label = needs === 1 ? "1 needs you" : `${needs} need you`;
  return (
    <SidebarRow
      icon={needs > 0 ? Lit : { svg: cat }}
      label="whodo"
      active={currentScreen?.screenId === "main"}
      onPress={() => openScreen({ screenId: "main" })}
      trailing={
        mark ? (
          <Text
            accessibilityLabel={[needs > 0 ? label : "", unknown ? "not everything can be seen" : ""].filter(Boolean).join(", ")}
            style={{
              color: needs > 0 ? lit : theme.colors.foregroundMuted,
              fontSize: theme.fontSize?.sm ?? 12,
              fontWeight: "600",
            }}
          >
            {mark}
          </Text>
        ) : undefined
      }
    />
  );
}
