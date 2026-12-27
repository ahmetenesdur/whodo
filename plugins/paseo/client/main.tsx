import type { PluginScreenProps } from "@getpaseo/plugin/client";
import { Icon, ProviderIcon, ScrollView, copyText, useToast } from "@getpaseo/plugin/client/ui";
import type { ReactNode } from "react";
import { Linking, Pressable, Text, View } from "react-native";
import { type Line, type Need, asks, toolName, where } from "../shared/look.ts";
import dark from "./dark.svg";
import eyes from "./eyes.svg";
import lit from "./lit.svg";
import { lasted, useLook } from "./use-look.ts";

const HOME = "https://github.com/ahmetenesdur/whodo";

type Props = Pick<PluginScreenProps, "theme">;

function useStyles({ theme }: Props) {
  const { colors, fontSize } = theme;
  return {
    title: { color: colors.foreground, fontSize: fontSize?.xl ?? 20, fontWeight: "600" },
    name: { color: colors.foreground, fontSize: fontSize?.base ?? 14, fontWeight: "600", flexShrink: 1 },
    text: { color: colors.foreground, fontSize: fontSize?.base ?? 14 },
    quiet: { color: colors.foregroundMuted, fontSize: fontSize?.sm ?? 12 },
    card: { backgroundColor: colors.surface1, borderColor: colors.border, borderWidth: 1, borderRadius: 10, overflow: "hidden" },
  } as const;
}

function Section({ title, theme, children }: Props & { title: string; children: ReactNode }) {
  const styles = useStyles({ theme });
  return (
    <View style={{ gap: 8 }}>
      <Text accessibilityRole="header" style={[styles.quiet, { fontWeight: "600" }]}>
        {title}
      </Text>
      <View style={styles.card}>{children}</View>
    </View>
  );
}

function Agent({ need, sure, first, now, theme }: Props & { need: Need; sure: boolean; first: boolean; now: number }) {
  const styles = useStyles({ theme });
  const { colors } = theme;
  return (
    <View
      accessible
      style={{
        flexDirection: "row",
        gap: 12,
        padding: 12,
        alignItems: "flex-start",
        borderTopWidth: first ? 0 : 1,
        borderTopColor: colors.border,
      }}
    >
      <View style={{ paddingTop: 1 }}>
        <ProviderIcon provider={need.tool} size={18} color={colors.foregroundMuted} />
      </View>
      <View style={{ flex: 1, gap: 3 }}>
        <View style={{ flexDirection: "row", gap: 12, justifyContent: "space-between" }}>
          <Text numberOfLines={2} style={styles.name}>
            {need.name || "A session"}
          </Text>
          <Text style={[styles.quiet, { flexShrink: 0 }]}>{lasted(need.since, now)}</Text>
        </View>
        <Text style={[styles.text, { color: sure ? colors.statusWarning : colors.foregroundMuted }]}>
          {`${toolName(need)} ${sure ? asks(need) : "may need you"}`}
        </Text>
        <Text style={styles.quiet}>{[where(need), need.project !== need.name && need.project].filter(Boolean).join(" · ")}</Text>
      </View>
    </View>
  );
}

function Seen({ line, now, theme }: Props & { line: Line; now: number }) {
  const styles = useStyles({ theme });
  const places = Object.entries(line.working).sort(([a], [b]) => a.localeCompare(b));
  return (
    <>
      {line.needs.length > 0 && (
        <Section title="Needs you" theme={theme}>
          {line.needs.map((need, i) => (
            <Agent key={i} need={need} sure first={i === 0} now={now} theme={theme} />
          ))}
        </Section>
      )}
      {line.maybe.length > 0 && (
        <Section title="May need you" theme={theme}>
          {line.maybe.map((need, i) => (
            <Agent key={i} need={need} sure={false} first={i === 0} now={now} theme={theme} />
          ))}
        </Section>
      )}
      {places.length > 0 && (
        <Section title="Working" theme={theme}>
          <Text style={[styles.text, { padding: 12 }]}>{places.map(([place, count]) => `${count} in ${place}`).join(", ")}</Text>
        </Section>
      )}
      {line.unseen.length > 0 && (
        <Section title="Cannot be seen now" theme={theme}>
          <Text style={[styles.text, { padding: 12, color: theme.colors.statusWarning }]}>{line.unseen.join(", ")}</Text>
        </Section>
      )}
    </>
  );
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

export function Main({ theme, layout, host }: PluginScreenProps) {
  const styles = useStyles({ theme });
  const { look, error, now } = useLook();
  const line = look?.line ?? null;
  const needs = line?.needs.length ?? 0;
  const calm = line !== null && needs + line.maybe.length + line.unseen.length === 0;
  const [title, about] = error
    ? ["Nothing to see", error]
    : look?.state === "missing"
      ? ["whodo is not installed", `This plugin shows what the whodo command sees. Install it on ${host.label}:`]
      : look?.state === "old"
        ? ["whodo is too old", `Update it on ${host.label}:`]
        : look?.state === "ended"
          ? ["whodo stopped", [look.why, "It is started again by itself."].filter(Boolean).join("\n")]
          : look?.state === "newer"
            ? ["This plugin is too old", "Update it in Settings › Plugins; whodo is newer."]
            : !line
              ? ["Looking around…", ""]
              : needs > 0
                ? needs === 1
                  ? ["1 agent needs you", "Answer it where it runs. This only shows it."]
                  : [`${needs} agents need you`, "Answer them where they run. This only shows them."]
                : calm
                  ? ["All dark.", "Nobody outside Paseo needs you."]
                  : ["Nobody seems to need you", "But not everything can be seen."];
  return (
    <ScrollView
      style={{ flex: 1, backgroundColor: theme.colors.surface0 }}
      contentContainerStyle={{ padding: layout.compact ? 16 : 24, gap: 24, width: "100%", maxWidth: 640, alignSelf: "center" }}
    >
      <View style={{ flexDirection: "row", gap: 16, alignItems: "center" }}>
        <Icon icon={{ svg: needs > 0 ? lit : calm ? eyes : dark }} size={84} />
        <View accessibilityLiveRegion="polite" style={{ flex: 1, gap: 4 }}>
          <Text style={styles.title}>{title}</Text>
          {about ? <Text style={[styles.text, { color: theme.colors.foregroundMuted }]}>{about}</Text> : null}
        </View>
      </View>
      {look?.state === "missing" && <Setup command="brew install ahmetenesdur/tap/whodo" theme={theme} />}
      {look?.state === "old" && <Setup command="brew upgrade whodo" theme={theme} />}
      {line && <Seen line={line} now={now} theme={theme} />}
    </ScrollView>
  );
}
