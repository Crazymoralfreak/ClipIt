// Privacy: what is not recorded, what happens to secrets, and what of the
// history other programs and the system may see.

import { useState } from "react";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import { isMac } from "../../lib/platform";
import type { Settings } from "../../types";
import { Button, Checkbox, Field, NumberInput, PageFrame, Section, Segmented, Tag, TextInput } from "../../ui";
import "./privacy.css";

export default function PrivacyPage() {
  const { t } = useT();
  const { info, settings, saveSettings, navigate, confirm } = useApp();
  const [processName, setProcessName] = useState("");
  const set = (patch: Partial<Settings>) => void saveSettings({ ...settings, ...patch });

  const addProcess = () => {
    const name = processName.trim();
    if (name !== "" && !settings.blockedProcesses.some((item) => item.toLowerCase() === name.toLowerCase())) {
      set({ blockedProcesses: [...settings.blockedProcesses, name] });
    }
    setProcessName("");
  };

  // The search of the system keeps its own copy of what it is given: the user agrees to that first.
  const setOsSearch = async (enabled: boolean) => {
    if (
      enabled &&
      !(await confirm({
        title: t("privacy.osSearch"),
        text: isMac() ? t("privacy.osSearchAskMac") : t("privacy.osSearchAsk"),
        confirmLabel: t("privacy.osSearchAllow"),
      }))
    ) {
      return;
    }
    set({ osSearch: enabled });
  };

  return (
    <PageFrame title={t("nav.privacy")}>
      <Section
        title={t("privacy.capture")}
        summary={settings.incognito ? <Tag tone="warning">{t("privacy.incognitoOn")}</Tag> : undefined}
        collapsible
      >
        <Field label="" hint={t("privacy.incognitoHint")}>
          <Checkbox
            checked={settings.incognito}
            onChange={(incognito) => set({ incognito })}
            label={t("privacy.incognito")}
          />
        </Field>
        <Field label={t("privacy.blacklist")} hint={t("privacy.blacklistHint")}>
          <TextInput
            wide
            value={processName}
            onChange={setProcessName}
            placeholder={isMac() ? "KeePassXC" : "keepass.exe"}
            aria-label={t("privacy.addProcess")}
            spellCheck={false}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                addProcess();
              }
            }}
          />
          <Button disabled={processName.trim() === ""} onClick={addProcess}>
            {t("common.add")}
          </Button>
        </Field>
        {settings.blockedProcesses.length > 0 ? (
          <ul className="privacy-list">
            {settings.blockedProcesses.map((name) => (
              <li key={name}>
                <span className="path-text">{name}</span>
                <Button
                  small
                  variant="ghost"
                  onClick={() => set({ blockedProcesses: settings.blockedProcesses.filter((item) => item !== name) })}
                >
                  {t("common.remove")}
                </Button>
              </li>
            ))}
          </ul>
        ) : null}
      </Section>

      <Section title={t("privacy.secrets")} collapsible>
        <Field
          label={t("privacy.secretPolicy")}
          hint={
            settings.secretPolicy === "never"
              ? t("privacy.secretNeverHint")
              : settings.secretPolicy === "memory"
                ? t("privacy.secretMemoryHint")
                : t("privacy.secretKeepWarn")
          }
        >
          <Segmented
            value={settings.secretPolicy}
            options={[
              { value: "never", label: t("privacy.secretNever") },
              { value: "memory", label: t("privacy.secretMemory") },
              { value: "keep", label: t("privacy.secretKeep") },
            ]}
            onChange={(secretPolicy) => set({ secretPolicy })}
          />
        </Field>
        {settings.secretPolicy === "memory" ? (
          <Field label={t("privacy.secretTtl")}>
            <NumberInput
              value={settings.secretTtlSecs}
              min={1}
              max={86_400}
              wide
              lazy
              suffix={t("common.seconds")}
              onChange={(secretTtlSecs) => set({ secretTtlSecs })}
            />
          </Field>
        ) : null}
        <Field label="">
          <div className="stack">
            <Checkbox
              checked={settings.storeWeakSecrets}
              onChange={(storeWeakSecrets) => set({ storeWeakSecrets })}
              label={t("privacy.weakSecrets")}
              title={t("privacy.weakSecretsHint")}
            />
            <Checkbox
              checked={settings.detectPassport}
              onChange={(detectPassport) => set({ detectPassport })}
              label={t("privacy.passport")}
              title={t("privacy.passportHint")}
            />
          </div>
        </Field>
      </Section>

      <Section title={t("privacy.outside")} collapsible>
        <Field label="" hint={t("privacy.screenProtectionHint")}>
          <Checkbox
            checked={settings.screenProtection}
            onChange={(screenProtection) => set({ screenProtection })}
            label={t("privacy.screenProtection")}
          />
        </Field>
        {info.osSearch ? (
          <Field label="" hint={isMac() ? t("privacy.osSearchHintMac") : t("privacy.osSearchHint")}>
            <Checkbox
              checked={settings.osSearch}
              onChange={(enabled) => void setOsSearch(enabled)}
              label={t("privacy.osSearch")}
            />
          </Field>
        ) : null}
        {info.platform === "windows" ? (
          <Field label="" hint={t("privacy.clearWindowsHistoryHint")}>
            <Checkbox
              checked={settings.clearWindowsHistory}
              onChange={(clearWindowsHistory) => set({ clearWindowsHistory })}
              label={t("privacy.clearWindowsHistory")}
            />
          </Field>
        ) : null}
        <Field label="" hint={t("journal.hint")}>
          <Checkbox checked={settings.journal} onChange={(journal) => set({ journal })} label={t("journal.keep")} />
          <Button small onClick={() => navigate("journal")}>
            {t("nav.journal")}
          </Button>
        </Field>
      </Section>
    </PageFrame>
  );
}
