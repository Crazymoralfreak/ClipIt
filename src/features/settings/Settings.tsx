// Settings of the application. Every change is saved and applied at once.

import { api } from "../../api";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import { isMac } from "../../lib/platform";
import { ACCENTS, LANGUAGES, type Accent, type Settings } from "../../types";
import { Button, Checkbox, cx, Field, PageFrame, Progress, Section, Segmented, Select, Tag } from "../../ui";
import { FolderIcon, RefreshIcon } from "../../ui/icons";
import { canInstall, installFailed, updateBusy, updatePending } from "./update";
import "./settings.css";

/** A row of colours; each shows its light and its dark shade. */
function AccentPicker({ value, onChange }: { value: Accent; onChange: (accent: Accent) => void }) {
  const { td } = useT();
  return (
    <div className="swatches" role="radiogroup">
      {ACCENTS.map((accent) => {
        const name = td(`settings.accentName.${accent}`);
        return (
          <button
            key={accent}
            type="button"
            role="radio"
            aria-checked={accent === value}
            aria-label={name}
            title={name}
            data-accent={accent}
            className={cx("swatch", accent === value && "swatch-active")}
            onClick={() => onChange(accent)}
          />
        );
      })}
    </div>
  );
}

export default function SettingsPage() {
  const { t, td } = useT();
  const { info, settings, saveSettings, update, showError } = useApp();
  const set = (patch: Partial<Settings>) => void saveSettings({ ...settings, ...patch });

  const failed = installFailed(update);
  const stateText = td(`update.state.${update.state}`, { version: update.version ?? "" });
  // A closed group still tells what matters: the language in use, and an update that is waiting or on its way.
  const languageName =
    LANGUAGES.find((language) => language.code === settings.language)?.name ?? t("settings.languageSystem");

  return (
    <PageFrame title={t("nav.settings")}>
      <Section title={t("settings.interface")} summary={<span>{languageName}</span>} collapsible>
        <Field label={t("settings.language")}>
          <Select
            value={settings.language}
            options={[
              { value: "", label: t("settings.languageSystem") },
              ...LANGUAGES.map((language) => ({ value: language.code as string, label: language.name })),
            ]}
            onChange={(language) => set({ language })}
          />
        </Field>
        <Field label={t("settings.theme")}>
          <Segmented
            value={settings.theme}
            options={[
              { value: "system", label: t("settings.themeSystem") },
              { value: "light", label: t("settings.themeLight") },
              { value: "dark", label: t("settings.themeDark") },
            ]}
            onChange={(theme) => set({ theme })}
          />
        </Field>
        <Field label={t("settings.accent")}>
          <AccentPicker value={settings.accent} onChange={(accent) => set({ accent })} />
        </Field>
      </Section>

      <Section title={isMac() ? "macOS" : t("settings.system")} collapsible defaultOpen={false}>
        <Field label="">
          <div className="stack">
            <Checkbox
              checked={settings.closeToTray}
              onChange={(closeToTray) => set({ closeToTray })}
              label={isMac() ? t("settings.closeToTrayMac") : t("settings.closeToTray")}
            />
            <Checkbox
              checked={settings.autostart}
              onChange={(autostart) => set({ autostart })}
              label={isMac() ? t("settings.autostartMac") : t("settings.autostart")}
            />
            <Checkbox
              checked={settings.startMinimized}
              onChange={(startMinimized) => set({ startMinimized })}
              label={t("settings.startMinimized")}
            />
          </div>
        </Field>
      </Section>

      <Section
        title={t("settings.updates")}
        summary={updatePending(update.state) ? <Tag tone="ok">{stateText}</Tag> : <span>{info.version}</span>}
        collapsible
        defaultOpen={false}
      >
        <Field label="">
          <Checkbox
            checked={settings.checkUpdates}
            onChange={(checkUpdates) => set({ checkUpdates })}
            label={t("settings.checkUpdates")}
          />
        </Field>
        <Field label={t("settings.channel")} hint={t("settings.channelHint")}>
          <Segmented
            value={settings.updateChannel}
            options={[
              { value: "stable", label: t("settings.channelStable") },
              { value: "beta", label: t("settings.channelBeta") },
            ]}
            onChange={(updateChannel) => set({ updateChannel })}
          />
        </Field>
        <Field
          label={t("settings.version", { version: info.version })}
          hint={
            !update.portable
              ? t("settings.updateAsk")
              : isMac()
                ? t("settings.updatePortableMac")
                : t("settings.updatePortable")
          }
        >
          <span>{failed ? t("update.installFailed", { version: update.version ?? "" }) : stateText}</span>
          {canInstall(update) ? (
            <Button small variant="primary" onClick={() => api.updateInstall().catch(showError)}>
              {t("update.install")}
            </Button>
          ) : null}
          <Button
            small
            className="btn-with-icon"
            disabled={updateBusy(update.state)}
            onClick={() => api.updateCheck().catch(showError)}
          >
            <RefreshIcon />
            {t("settings.checkNow")}
          </Button>
        </Field>
        {update.state === "downloading" ? <Progress done={update.downloaded} total={update.total} /> : null}
      </Section>

      <Section title={t("settings.data")} collapsible defaultOpen={false}>
        <Field label={t("settings.dataFolder")} hint={info.portable ? t("settings.portable") : undefined}>
          <span className="path-text">{info.dataDir}</span>
          <Button small className="btn-with-icon" onClick={() => api.revealData().catch(showError)}>
            <FolderIcon />
            {t("common.openFolder")}
          </Button>
        </Field>
        <Field label={t("settings.logs")}>
          <Button small className="btn-with-icon" onClick={() => api.revealLogs().catch(showError)}>
            <FolderIcon />
            {t("common.openFolder")}
          </Button>
        </Field>
      </Section>
    </PageFrame>
  );
}
