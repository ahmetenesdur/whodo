import { Icon } from "@getpaseo/plugin/client/ui";
import { Text, View } from "react-native";
import type { Agent } from "../shared/look.ts";
import dark from "./dark.svg";
import eyes from "./eyes.svg";
import lit from "./lit.svg";

/** The colors of whodo's sign, the same in every theme. */
const [LIGHT, NIGHT] = ["#FFC45A", "#3B5AA0"];

/** A window for every agent. A light is on, with the cat in it, where one needs the user; a cat in the dark: nobody does. */
export function Street({ agents, calm, room, color }: { agents: Agent[]; calm: boolean; room: number; color: string }) {
  // A window keeps its place while it is there; only the light moves.
  const street = agents.slice(0, room).sort((a, b) => (a.id < b.id ? -1 : 1));
  const watcher = calm ? Math.floor(street.length / 2) : -1;
  return (
    <View accessible={false} style={{ flexDirection: "row", alignItems: "flex-end", gap: 5 }}>
      {street.length === 0 && <Icon icon={{ svg: calm ? eyes : dark }} size={32} />}
      {street.map((one, i) => (
        <Icon
          key={one.id || i}
          icon={{ svg: one.state === "needs" ? lit : i === watcher ? eyes : dark }}
          size={one.state === "needs" ? 32 : 20 + 4 * (one.name.length % 3)}
        />
      ))}
      {agents.length > room && <Text style={{ color, fontSize: 12 }}>{`+${agents.length - room}`}</Text>}
    </View>
  );
}

/** The same, small enough for a row of the sidebar. */
export function Windows({ agents }: { agents: Agent[] }) {
  return (
    <View accessible={false} style={{ flexDirection: "row", gap: 2 }}>
      {agents.slice(0, 6).map((one, i) => (
        <View
          key={one.id || i}
          style={{ width: 6, height: 9, borderRadius: 1, backgroundColor: one.state === "needs" ? LIGHT : NIGHT }}
        />
      ))}
    </View>
  );
}
