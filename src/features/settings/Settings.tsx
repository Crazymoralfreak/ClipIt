// Settings of the application. Every change is saved and applied at once.

import { useEffect, useState } from "react";
import { api } from "../../api";
import { useAppEvent } from "../../api/events";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import { isMac } from "../../lib/platform";
import {
  ACCENTS,
  HOTKEY_SETTINGS,
  LANGUAGES,
  OVERFLOWS,
  type Accent,
  type BindingStatus,
  type ExportFormat,
  type Imported,
  type Settings,
} from "../../types";
import {
  Button,
  Checkbox,
  cx,
  Field,
  Menu,
  NumberInput,
  PageFrame,
  Progress,
  Section,
  Segmented,
  Select,
  Tag,
  type Option,
} from "../../ui";
import { FolderIcon, RefreshIcon } from "../../ui/icons";
import { sizeLabel } from "../history/entryView";
import { useHistoryUsage } from "../history/useHistoryUsage";
import { hotkeyLabel } from "./hotkey";
import { HotkeyInput } from "./HotkeyInput";
import { languageName, QUICK_MODIFIERS, SEPARATORS, separatorName } from "./options";
import { canInstall, installFailed, updateBusy, updatePending } from "./update";
import "./settings.css";

const EXPORT_FORMATS: readonly ExportFormat[] = ["json", "csv", "txt"];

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

/** A limit that can be switched off: a tick and a number. */
function Limit({
  value,
  fallback,
  min,
  max,
  label,
  suffix,
  onChange,
}: {
  value: number | null;
  /** The number offered when the limit is switched on. */
  fallback: number;
  min: number;
  max: number;
  label: string;
  suffix?: string;
  onChange: (value: number | null) => void;
}) {
  return (
    <>
      <Checkbox checked={value !== null} onChange={(on) => onChange(on ? fallback : null)} label={label} />
      {value !== null ? (
        <NumberInput value={value} min={min} max={max} suffix={suffix} wide lazy onChange={onChange} />
      ) : null}
    </>
  );
}

export default function SettingsPage() {
  const { t, td, language } = useT();
  const { info, settings, saveSettings, update, showError, notify } = useApp();
  const [bindings, setBindings] = useState<BindingStatus[]>([]);
  const usage = useHistoryUsage(showError);
  const set = (patch: Partial<Settings>) => void saveSettings({ ...settings, ...patch });

  useEffect(() => {
    api.hotkeysStatus().then(setBindings).catch(showError);
  }, [showError]);
  useAppEvent("hotkeys:changed", setBindings);

  const refused = bindings.filter((binding) => !binding.registered);
  /** The quick paste shortcuts another program holds, as the user reads them. */
  const quickTaken = refused
    .filter((binding) => binding.setting === "quickPasteModifiers")
    .map((binding) => hotkeyLabel(binding.keys))
    .join(", ");
  const failed = installFailed(update);
  const stateText = td(`update.state.${update.state}`, { version: update.version ?? "" });
  // A closed group still tells what matters: the language in use, and an update that is waiting or on its way.
  const shownLanguage =
    LANGUAGES.find((item) => item.code === settings.language)?.name ?? t("settings.languageSystem");

  const separators: Option<string>[] = SEPARATORS.map((value) => ({
    value,
    label: td(`settings.separator.${separatorName(value)}`),
  }));
  if (!SEPARATORS.includes(settings.batchSeparator)) {
    separators.push({ value: settings.batchSeparator, label: JSON.stringify(settings.batchSeparator) });
  }

  const quickOptions: Option<string>[] = [
    { value: "", label: t("hotkeys.quickOff") },
    ...QUICK_MODIFIERS.map((value) => ({ value, label: `${hotkeyLabel(`${value}+Digit1`)} … 9` })),
  ];
  if (!quickOptions.some((option) => option.value === settings.quickPasteModifiers)) {
    quickOptions.push({
      value: settings.quickPasteModifiers,
      label: `${hotkeyLabel(`${settings.quickPasteModifiers}+Digit1`)} … 9`,
    });
  }

  const imported = (done: Imported | null) => {
    if (done !== null) {
      notify(t("transfer.imported", { added: done.added, skipped: done.skipped }));
    }
  };
  const exported = (count: number | null) => {
    if (count !== null) {
      notify(t("transfer.exported", { count }));
    }
  };

  return (
    <PageFrame title={t("nav.settings")}>
      <Section title={t("settings.interface")} summary={<span>{shownLanguage}</span>} collapsible>
        <Field label={t("settings.language")}>
          <Select
            value={settings.language}
            options={[
              { value: "", label: t("settings.languageSystem") },
              ...LANGUAGES.map((item) => ({ value: item.code as string, label: item.name })),
            ]}
            onChange={(next) => set({ language: next })}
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
        title={t("hotkeys.title")}
        summary={refused.length > 0 ? <Tag tone="danger">{t("hotkeys.someTaken")}</Tag> : undefined}
        collapsible
        defaultOpen={false}
      >
        {HOTKEY_SETTINGS.map((setting) => {
          const name = td(`hotkeys.name.${setting}`);
          const taken = settings[setting] !== "" && refused.some((binding) => binding.setting === setting);
          return (
            <Field key={setting} label={name} error={taken ? t("hotkeys.state.taken") : undefined}>
              <HotkeyInput
                value={settings[setting]}
                onChange={(keys) => void saveSettings({ ...settings, [setting]: keys })}
                label={name}
              />
            </Field>
          );
        })}
        <Field
          label={t("hotkeys.name.quickPasteModifiers")}
          hint={t("hotkeys.quickHint")}
          error={quickTaken === "" ? undefined : t("hotkeys.quickTaken", { keys: quickTaken })}
        >
          <Select
            value={settings.quickPasteModifiers}
            options={quickOptions}
            onChange={(quickPasteModifiers) => set({ quickPasteModifiers })}
          />
        </Field>
        <p className="field-hint">{t("hotkeys.hint")}</p>
      </Section>

      <Section title={t("settings.history")} collapsible defaultOpen={false}>
        <Field
          label={t("settings.keep")}
          hint={
            usage === null ? undefined : t("settings.usage", { count: usage.entries, size: sizeLabel(usage.bytes) })
          }
          error={usage?.full ? t("history.full") : undefined}
        >
          <div className="stack">
            <div className="row">
              <Limit
                value={settings.historyMaxAgeDays}
                fallback={30}
                min={1}
                max={3650}
                label={t("settings.maxAge")}
                suffix={t("common.days")}
                onChange={(historyMaxAgeDays) => set({ historyMaxAgeDays })}
              />
            </div>
            <div className="row">
              <Limit
                value={settings.historyMaxEntries}
                fallback={10_000}
                min={10}
                max={1_000_000}
                label={t("settings.maxEntries")}
                onChange={(historyMaxEntries) => set({ historyMaxEntries })}
              />
            </div>
            <div className="row">
              <Limit
                value={settings.historyMaxMb}
                fallback={100}
                min={1}
                max={102_400}
                label={t("settings.maxSize")}
                suffix={t("common.mb")}
                onChange={(historyMaxMb) => set({ historyMaxMb })}
              />
            </div>
          </div>
        </Field>
        <Field label={t("settings.overflow")} hint={td(`settings.overflowHint.${settings.historyOverflow}`)}>
          <Segmented
            value={settings.historyOverflow}
            options={OVERFLOWS.map((value) => ({ value, label: td(`settings.overflowName.${value}`) }))}
            onChange={(historyOverflow) => set({ historyOverflow })}
          />
        </Field>
        <Field label={t("settings.maxText")} hint={t("settings.maxSizeHint")}>
          <NumberInput
            value={settings.maxTextKb}
            min={1}
            max={65_536}
            suffix={t("common.kb")}
            wide
            lazy
            onChange={(maxTextKb) => set({ maxTextKb })}
          />
        </Field>
        <Field label={t("settings.maxImage")}>
          <NumberInput
            value={settings.maxImageMb}
            min={1}
            max={512}
            suffix={t("common.mb")}
            wide
            lazy
            onChange={(maxImageMb) => set({ maxImageMb })}
          />
        </Field>
      </Section>

      <Section title={t("settings.pasting")} collapsible defaultOpen={false}>
        <Field label={t("settings.batchSeparator")} hint={t("settings.batchSeparatorHint")}>
          <Select
            value={settings.batchSeparator}
            options={separators}
            onChange={(batchSeparator) => set({ batchSeparator })}
          />
        </Field>
        {info.ocrLanguages.length > 0 ? (
          <Field label={t("settings.ocrLanguage")} hint={t("settings.ocrLanguageHint")}>
            <Select
              value={info.ocrLanguages.includes(settings.ocrLanguage) ? settings.ocrLanguage : ""}
              options={[
                { value: "", label: t("settings.ocrLanguageAuto") },
                ...info.ocrLanguages.map((code) => ({ value: code, label: languageName(code, language) })),
              ]}
              onChange={(ocrLanguage) => set({ ocrLanguage })}
            />
          </Field>
        ) : null}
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
        <Field label={t("settings.transfer")} hint={t("settings.transferHint")}>
          <Menu
            small
            label={t("transfer.export")}
            items={EXPORT_FORMATS.map((format) => ({
              key: format,
              label: td(`transfer.format.${format}`),
              onSelect: () => void api.historyExport(format).then(exported).catch(showError),
            }))}
          />
          <Button small onClick={() => void api.historyImport().then(imported).catch(showError)}>
            {t("transfer.import")}
          </Button>
        </Field>
      </Section>
    </PageFrame>
  );
}
