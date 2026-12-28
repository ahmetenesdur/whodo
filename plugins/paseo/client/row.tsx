import { type PluginSidebarItemProps, useHosts, useSubscription } from "@getpaseo/plugin/client";
import { SidebarRow, useToast } from "@getpaseo/plugin/client/ui";
import { useEffect, useState } from "react";
import { View } from "react-native";
import { type Light, lights } from "../shared/light.ts";
import dark from "./dark.svg";
import eyes from "./eyes.svg";
import lit from "./lit.svg";
import type { Place } from "./place.ts";
import { about, sign } from "./words.ts";

const SIGNS = { lit, eyes, dark };

/** The colors of whodo's windows, the same in every theme. */
const [LIGHT, NIGHT] = ["#FFC45A", "#3B5AA0"];

/** Seconds until a row listens again after Paseo has ended it, as when Paseo itself was restarted on that computer. */
const AGAIN = 3;

/** The row in the sidebar: what matters most, and a small window for everybody, lit where somebody needs the user. */
export function rowOf({ open, leave, useShown }: Place) {
  /** What came last, so that a row that is drawn anew does not begin in the dark. */
  let latest: Light | null | undefined;

  /** The light: null while there is no connection and nobody knows, undefined until the first one has come. */
  function useLight(host: string): Light | null | undefined {
    const [light, setLight] = useState(latest);
    const [round, setRound] = useState(0);
    const keep = (one: Light | null) => {
      latest = one;
      setLight(one);
    };
    const { status } = useSubscription(lights, { round }, keep);
    const isOver = status === "closed" || status === "error";
    useEffect(() => {
      if (!isOver) return;
      const again = setTimeout(() => setRound((last) => last + 1), AGAIN * 1000);
      return () => clearTimeout(again);
    }, [isOver, round]);
    const isOnline = useHosts().some((one) => one.serverId === host && one.status === "online");
    const isLost = isOver || !isOnline;
    useEffect(() => {
      if (isLost && latest) keep(null);
    }, [isLost]);
    return isLost && light ? null : light;
  }

  return function Row({ host }: PluginSidebarItemProps) {
    const isShown = useShown(host.id);
    const light = useLight(host.id);
    const toast = useToast();
    const words = light === undefined ? "" : about(light);
    const failed = (error: unknown) => toast.error(error instanceof Error ? error.message : String(error));
    return (
      <SidebarRow
        icon={{ svg: SIGNS[sign(light)] }}
        label={words ? `whodo · ${words}` : "whodo"}
        active={isShown}
        onPress={() => void (isShown ? leave(host.id) : open()).catch(failed)}
        trailing={
          light && (
            <View accessible={false} style={{ flexDirection: "row", gap: 2 }}>
              {light.windows.map((isLit, i) => (
                <View key={i} style={{ width: 6, height: 9, borderRadius: 1, backgroundColor: isLit ? LIGHT : NIGHT }} />
              ))}
            </View>
          )
        }
      />
    );
  };
}
