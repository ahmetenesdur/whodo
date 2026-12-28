import { type PluginScreenProps, useHosts } from "@getpaseo/plugin/client";
import { Icon, ProviderIcon, ScrollView, copyText, useToast } from "@getpaseo/plugin/client/ui";
import { type ReactNode, useState } from "react";
import { Linking, Pressable, Text, View } from "react-native";
import { type Agent, type Line, type Look, type Marks, asks, toolName, where } from "../shared/look.ts";
import { Street } from "./street.tsx";
import { useLook, useMarks } from "./use-look.ts";
import { answer, atWork, everybody, finished, isCalm, lasted, stuck } from "./words.ts";

const HOME = "https://github.com/ahmetenesdur/whodo";
const INSTALL = "brew install ahmetenesdur/tap/whodo";
const UPDATE = "brew upgrade whodo";

type Props = Pick<PluginScreenProps, "theme">;

function useStyles({ theme }: Props) {
  const { colors, fontSize } = theme;
  return {
    title: { color: colors.foreground, fontSize: fontSize?.xl ?? 20, fontWeight: "600" },
    name: { color: colors.foreground, fontSize: fontSize?.base ?? 14, fontWeight: "500" },
    text: { color: colors.foreground, fontSize: fontSize?.base ?? 14 },
    quiet: { color: colors.foregroundMuted, fontSize: fontSize?.sm ?? 12 },
    card: { backgroundColor: colors.surface1, borderColor: colors.border, borderWidth: 1, borderRadius: 10, overflow: "hidden" },
  } as const;
}

/** `side`: what stands at the right end of its heading. */
function Section({ title, side, theme, children }: Props & { title: string; side?: ReactNode; children: ReactNode }) {
  const styles = useStyles({ theme });
  return (
    <View style={{ gap: 8 }}>
      <View style={{ flexDirection: "row", justifyContent: "space-between", gap: 12, paddingHorizontal: 12 }}>
        <Text accessibilityRole="header" style={[styles.quiet, { fontWeight: "600", flexShrink: 1 }]}>
          {title}
        </Text>
        {typeof side === "string" ? <Text style={styles.quiet}>{side}</Text> : side}
      </View>
      <View style={styles.card}>{children}</View>
    </View>
  );
}

/** Words that can be pressed; the room around them belongs to them too. */
function Link({ label, onPress, theme }: Props & { label: string; onPress: () => void }) {
  const styles = useStyles({ theme });
  return (
    <Pressable accessibilityRole="button" hitSlop={14} onPress={onPress}>
      <Text style={[styles.quiet, { color: theme.colors.foreground, fontWeight: "600" }]}>{label}</Text>
    </Pressable>
  );
}

/** `room`: others in the list can be opened, so this one leaves room for their arrow. */
function AgentRow({ one, first, now, open, room, theme }: RowProps & Props) {
  const styles = useStyles({ theme });
  const { colors } = theme;
  const does = {
    needs: one.kind ? asks(one) : one.doing || asks(one),
    maybe: one.doing || "may need you",
    done: one.doing === "Finished" ? "" : one.doing,
  }[one.state];
  const about = [
    does ?? one.doing,
    does === undefined && one.steps > 0 && `${one.steps_done} of ${one.steps} steps`,
    // Paseo is where the user is already, and of another computer whodo knows no more than its name.
    one.machine && one.place === "a terminal" ? `on ${one.machine}` : (one.place !== "Paseo" || one.machine) && where(one),
    one.project !== one.name && one.project,
  ].filter(Boolean);
  const side = one.since > 0 ? lasted(one.since, now) : one.cpu >= 3 ? `${one.cpu}%` : "";
  return (
    <Pressable
      accessibilityLabel={[one.name || "A session", toolName(one), ...about, side].filter(Boolean).join(", ")}
      accessibilityRole={open ? "button" : undefined}
      disabled={!open}
      onPress={open}
      style={({ pressed }) => ({
        flexDirection: "row",
        gap: 12,
        paddingHorizontal: 12,
        paddingVertical: 10,
        alignItems: "center",
        borderTopWidth: first ? 0 : 1,
        borderTopColor: colors.border,
        backgroundColor: pressed ? colors.surface2 : "transparent",
      })}
    >
      <ProviderIcon provider={one.tool} hostId={open && one.server} size={18} color={colors.foregroundMuted} />
      <View style={{ flex: 1, gap: 2 }}>
        <Text numberOfLines={2} style={styles.name}>
          {one.name || "A session"}
        </Text>
        <Text numberOfLines={2} style={styles.quiet}>
          {about.map((part, i) => (
            <Text key={i} style={i === 0 && one.state === "needs" ? { color: colors.statusWarning } : undefined}>
              {i === 0 ? capital(String(part)) : ` · ${part}`}
            </Text>
          ))}
        </Text>
      </View>
      {side ? <Text style={styles.quiet}>{side}</Text> : null}
      {room && <View style={{ width: 16 }}>{open && <Icon name="ChevronRight" size={16} color={colors.foregroundMuted} />}</View>}
    </Pressable>
  );
}

interface RowProps {
  one: Agent;
  first: boolean;
  now: number;
  open?: () => void;
  room: boolean;
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

/** A list that can be long: the first ones, and the others when they are asked for. */
function Agents({ title, side, agents, most = 8, now, open, theme }: ListProps & Props) {
  const [all, setAll] = useState(false);
  if (agents.length === 0) return null;
  const shown = all || agents.length <= most + 1 ? agents : agents.slice(0, most);
  const left = agents.length - shown.length;
  const room = shown.some((one) => open(one) !== undefined);
  return (
    <Section title={title} side={side} theme={theme}>
      {shown.map((one, i) => (
        <AgentRow key={one.id || i} one={one} first={i === 0} now={now} open={open(one)} room={room} theme={theme} />
      ))}
      {left > 0 && (
        <View
          style={{ padding: 12, alignItems: "center", borderTopWidth: most > 0 ? 1 : 0, borderTopColor: theme.colors.border }}
        >
          <Link label={most > 0 ? `Show ${left} more` : `Show ${left}`} onPress={() => setAll(true)} theme={theme} />
        </View>
      )}
    </Section>
  );
}

interface ListProps {
  title: string;
  side?: ReactNode;
  agents: Agent[];
  /** How many are shown at first. */
  most?: number;
  now: number;
  open: (one: Agent) => (() => void) | undefined;
}

/** `label`: what this computer is called. */
function Computer({ computer, line, label, theme }: ComputerProps & Props) {
  const styles = useStyles({ theme });
  const agents = everybody(line).filter((one) => one.machine === computer.name);
  const own = agents.map((one): [string, number] => [one.name || "A session", one.cpu]);
  const big = [...own, ...computer.others].filter(([, percent]) => percent >= 3).sort(([, a], [, b]) => b - a);
  return (
    <Section title={computer.name || label} side={`${computer.cpu}% busy`} theme={theme}>
      <View style={{ padding: 12, gap: 10 }}>
        {big.length === 0 && <Text style={styles.quiet}>Nothing keeps it busy.</Text>}
        {big.slice(0, 4).map(([name, percent], i) => (
          <View key={i} style={{ gap: 5 }}>
            <View style={{ flexDirection: "row", justifyContent: "space-between", gap: 12 }}>
              <Text numberOfLines={1} style={[styles.quiet, { color: theme.colors.foreground, flexShrink: 1 }]}>
                {name}
              </Text>
              <Text style={styles.quiet}>{`${percent}%`}</Text>
            </View>
            <View style={{ height: 3, borderRadius: 2, backgroundColor: theme.colors.surface2 }}>
              <View
                style={{
                  height: 3,
                  borderRadius: 2,
                  width: `${Math.min(100, percent)}%`,
                  backgroundColor: theme.colors.foregroundMuted,
                }}
              />
            </View>
          </View>
        ))}
      </View>
    </Section>
  );
}

interface ComputerProps {
  computer: Line["computers"][number];
  line: Line;
  label: string;
}

function Seen({ line, seen, now, open, label, onSeen, theme }: SeenProps & Props) {
  const styles = useStyles({ theme });
  const { fresh, earlier } = finished(line, seen);
  const places = Object.entries(line.working).sort(([a], [b]) => a.localeCompare(b));
  const list = { now, open, theme };
  return (
    <>
      <Agents title="Needs you" agents={line.needs} {...list} />
      <Agents title="May need you" agents={line.maybe} {...list} />
      {line.unseen.length > 0 && (
        <Section title="Cannot be seen now" theme={theme}>
          <Text style={[styles.text, { padding: 12, color: theme.colors.statusWarning }]}>{line.unseen.join(", ")}</Text>
        </Section>
      )}
      <Agents title="May be stuck" agents={stuck(line)} {...list} />
      <Agents
        title="Finished"
        side={<Link label="Mark as seen" onPress={() => onSeen([...fresh, ...earlier], true)} theme={theme} />}
        agents={fresh}
        most={5}
        {...list}
      />
      <Agents title="At work" side="CPU" agents={atWork(line)} {...list} />
      {!line.rest && places.length > 0 && (
        <Section title="At work" theme={theme}>
          <Text style={[styles.text, { padding: 12 }]}>{places.map(([place, count]) => `${count} in ${place}`).join(", ")}</Text>
        </Section>
      )}
      {line.computers.map((computer) => (
        <Computer key={computer.name} computer={computer} line={line} label={label} theme={theme} />
      ))}
      <Agents title="Finished earlier" agents={earlier} most={0} {...list} />
      {line.older > 0 && (
        <Text style={[styles.quiet, { paddingHorizontal: 12 }]}>{`${line.older} more finished before these.`}</Text>
      )}
      {!line.rest && (
        <View style={{ gap: 12 }}>
          <Text style={[styles.text, { paddingHorizontal: 12 }]}>Update whodo to see everybody:</Text>
          <Setup command={UPDATE} theme={theme} />
        </View>
      )}
    </>
  );
}

interface SeenProps {
  line: Line;
  seen: Marks;
  now: number;
  open: ListProps["open"];
  label: string;
  onSeen: (agents: Agent[], all: boolean) => void;
}

function Button({ label, onPress, theme }: Props & { label: string; onPress: () => void }) {
  const { colors, fontSize } = theme;
  return (
    <Pressable
      accessibilityRole="button"
      onPress={onPress}
      style={{
        minHeight: 44,
        paddingHorizontal: 16,
        justifyContent: "center",
        borderRadius: 8,
        borderWidth: 1,
        borderColor: colors.border,
        backgroundColor: colors.surface2,
      }}
    >
      <Text style={{ color: colors.foreground, fontSize: fontSize?.base ?? 14 }}>{label}</Text>
    </Pressable>
  );
}

function Setup({ command, theme }: Props & { command: string }) {
  const styles = useStyles({ theme });
  const toast = useToast();
  const copy = () =>
    copyText(command).then(
      () => toast.show("Copied", { variant: "success" }),
      () => toast.error("Could not copy"),
    );
  const more = () => void Linking.openURL(`${HOME}#install`).catch(() => toast.error(`Could not open ${HOME}`));
  return (
    <View style={{ gap: 12 }}>
      <View style={[styles.card, { padding: 12 }]}>
        <Text
          selectable
          style={{ color: theme.colors.foreground, fontSize: theme.fontSize?.code ?? 13, fontFamily: "monospace" }}
        >
          {command}
        </Text>
      </View>
      <View style={{ flexDirection: "row", flexWrap: "wrap", gap: 8 }}>
        <Button label="Copy" onPress={() => void copy()} theme={theme} />
        <Button label="Other ways to install" onPress={more} theme={theme} />
      </View>
    </View>
  );
}

/** Why there is nothing to show, and what to do about it. */
function trouble(look: Look | null, error: string | null, label: string): [title: string, about: string, command?: string] {
  if (error) return ["Nothing to see", error];
  switch (look?.state) {
    case "missing":
      return ["whodo is not installed", `This plugin shows what the whodo command sees. Install it on ${label}:`, INSTALL];
    case "old":
      return ["whodo is too old", `Update it on ${label}:`, UPDATE];
    case "ended":
      return ["whodo stopped", [look.why, "It is started again by itself."].filter(Boolean).join("\n")];
    case "newer":
      return ["This plugin is too old", "Update it in Settings › Plugins; whodo is newer."];
    default:
      return ["Looking around…", ""];
  }
}

export function Main({ theme, layout, host, navigation }: PluginScreenProps) {
  const styles = useStyles({ theme });
  const { look, error, now } = useLook();
  const { seen, mark } = useMarks(look && now);
  const hosts = useHosts();
  const toast = useToast();
  const line = seen && look?.line;
  const [title, about, command] = line ? answer(line, seen, now) : trouble(look, error, host.label);
  const onSeen = (agents: Agent[], all: boolean) =>
    void mark(agents, now, all).then((well) => well || toast.error("Could not be saved on this device"));
  const open = (one: Agent) => {
    // Another computer's agents can be opened only where this app reaches its Paseo.
    const reached = hosts.some(({ serverId, status }) => serverId === one.server && status === "online");
    if (!navigation || !one.agent || !reached) return undefined;
    return () => {
      if (one.state === "done") onSeen([one], false);
      navigation.openAgent({ agentId: one.agent, serverId: one.server });
    };
  };
  const there = line ? [...everybody(line).filter((one) => one.state !== "done"), ...finished(line, seen).fresh] : [];
  return (
    <ScrollView
      style={{ flex: 1, backgroundColor: theme.colors.surface0 }}
      contentContainerStyle={{ padding: layout.compact ? 16 : 24, gap: 24, width: "100%", maxWidth: 640, alignSelf: "center" }}
    >
      <View style={{ gap: 10, paddingHorizontal: 12 }}>
        <Street
          agents={there}
          calm={line ? isCalm(line) : false}
          room={layout.compact ? 9 : 16}
          color={theme.colors.foregroundMuted}
        />
        <View accessibilityLiveRegion="polite" style={{ gap: 4 }}>
          <Text style={styles.title}>{title}</Text>
          {about ? <Text style={[styles.text, { color: theme.colors.foregroundMuted }]}>{about}</Text> : null}
        </View>
      </View>
      {command && <Setup command={command} theme={theme} />}
      {line && <Seen line={line} seen={seen} now={now} open={open} label={host.label} onSeen={onSeen} theme={theme} />}
    </ScrollView>
  );
}
