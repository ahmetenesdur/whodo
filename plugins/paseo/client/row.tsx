import { type PluginClientContext, type PluginSidebarItemProps, useSubscription } from "@getpaseo/plugin/client";
import { SidebarRow, useToast } from "@getpaseo/plugin/client/ui";
import { useState } from "react";
import { View } from "react-native";
import { type Light, lights } from "../shared/light.ts";
import dark from "./dark.svg";
import eyes from "./eyes.svg";
import lit from "./lit.svg";
import { open, usePlace } from "./place.ts";
import { about, sign } from "./words.ts";

const SIGNS = { lit, eyes, dark };

/** The colors of whodo's windows, the same in every theme. */
const [LIGHT, NIGHT] = ["#FFC45A", "#3B5AA0"];

/** The row in the sidebar: what matters most, and a small window for everybody, lit where somebody needs the user. */
export function rowOf(client: PluginClientContext) {
  /** What came last, so that a row that is drawn anew does not begin in the dark. */
  let latest: Light | null = null;
  return function Row({ host }: PluginSidebarItemProps) {
    const { isShown, leave } = usePlace(host.id);
    const [light, setLight] = useState(latest);
    const [isStarting, setStarting] = useState(latest === null);
    const toast = useToast();
    const { status } = useSubscription(lights, {}, (one) => {
      latest = one;
      setLight(one);
      setStarting(false);
    });
    const isLost = status === "error" || status === "closed";
    const now = isLost ? null : light;
    const words = isStarting && !isLost ? "" : about(now);
    const failed = (error: unknown) => toast.error(error instanceof Error ? error.message : String(error));
    return (
      <SidebarRow
        icon={{ svg: SIGNS[sign(now)] }}
        label={words ? `whodo · ${words}` : "whodo"}
        active={isShown}
        onPress={() => (isShown ? leave() : void open(client).catch(failed))}
        trailing={
          now && (
            <View accessible={false} style={{ flexDirection: "row", gap: 2 }}>
              {now.windows.map((isLit, i) => (
                <View key={i} style={{ width: 6, height: 9, borderRadius: 1, backgroundColor: isLit ? LIGHT : NIGHT }} />
              ))}
            </View>
          )
        }
      />
    );
  };
}
