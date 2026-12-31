import { type PluginSurfaceProps, useSettings } from "@getpaseo/plugin/client";
import { SettingsCard, SettingsSection, SettingsSelect, SettingsSwitch } from "@getpaseo/plugin/client/ui";
import { Text } from "react-native";
import { WAITS, settings } from "../shared/light.ts";

const WORDS: Record<(typeof WAITS)[number], string> = {
  "0": "At once",
  "30": "After 30 seconds",
  "120": "After 2 minutes",
  "600": "After 10 minutes",
};

export function Settings({ theme }: PluginSurfaceProps) {
  const now = useSettings(settings);
  if (now.status !== "ready") {
    return <Text style={{ color: theme.colors.foregroundMuted }}>{now.status === "loading" ? "Loading…" : now.error}</Text>;
  }
  const { values, revision, save, saving, saveError } = now;
  return (
    <SettingsSection title="Notifications">
      <SettingsCard>
        <SettingsSwitch
          label="When an agent outside Paseo needs you"
          hint="On a Paseo that you share, everybody who may see all of it can get them, on their phones too."
          error={saveError ?? undefined}
          value={values.alerts}
          disabled={saving}
          onValueChange={(alerts) => void save({ ...values, alerts }, revision)}
        />
        <SettingsSelect
          label="Tell me"
          hint="Whoever you answer sooner is not worth a notification."
          value={values.wait}
          disabled={saving || !values.alerts}
          options={WAITS.map((value) => ({ value, label: WORDS[value] }))}
          onValueChange={(value) => void save({ ...values, wait: WAITS.find((wait) => wait === value) ?? "30" }, revision)}
        />
        <SettingsSwitch
          label="With the title of the session"
          hint="Without it they say which program needs you and where. What it asks for is never in them."
          value={values.titles}
          disabled={saving || !values.alerts}
          onValueChange={(titles) => void save({ ...values, titles }, revision)}
        />
      </SettingsCard>
    </SettingsSection>
  );
}
