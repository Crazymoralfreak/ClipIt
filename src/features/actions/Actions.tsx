// Actions: chains of transformations applied to a text before it is
// pasted, and the scripts in Lua that can be steps of them.

import { useCallback, useEffect, useState } from "react";
import { api, toAppError } from "../../api";
import { useAppEvent } from "../../api/events";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import { SIMPLE_TRANSFORMS, type Action, type Script, type Step } from "../../types";
import {
  Button,
  cx,
  EmptyState,
  Field,
  IconButton,
  PageFrame,
  Select,
  Tabs,
  TextArea,
  TextInput,
  type Option,
} from "../../ui";
import { DownIcon, PlusIcon, TrashIcon, UpIcon } from "../../ui/icons";
import { kindOf, moveStep, sameSteps, stepOf, stepsReady } from "./steps";
import "./actions.css";

/** Typing does not run the steps on every letter. */
const TRY_PAUSE = 300;
const SCRIPT_TEMPLATE = "-- text: the text to change\nreturn text:upper()\n";

interface Tried {
  text: string;
  failed: boolean;
}

/** Runs something on a sample a moment after either of them stops changing. */
function useTried(run: (() => Promise<string>) | null, key: string): Tried | null {
  const { error: errorText } = useT();
  const [tried, setTried] = useState<Tried | null>(null);

  useEffect(() => {
    if (run === null) {
      setTried(null);
      return;
    }
    let cancelled = false;
    const handle = window.setTimeout(() => {
      run()
        .then((text) => ({ text, failed: false }))
        .catch((error: unknown) => ({ text: errorText(toAppError(error)), failed: true }))
        .then((result) => {
          if (!cancelled) {
            setTried(result);
          }
        });
    }, TRY_PAUSE);
    return () => {
      cancelled = true;
      window.clearTimeout(handle);
    };
    // `key` names everything `run` works with.
  }, [key, errorText]);

  return tried;
}

function TryOut({ sample, onSample, tried }: { sample: string; onSample: (text: string) => void; tried: Tried | null }) {
  const { t } = useT();
  return (
    <>
      <Field label={t("actions.sample")}>
        <TextArea value={sample} onChange={onSample} rows={3} mono />
      </Field>
      <Field label={t("actions.result")}>
        <pre className={cx("actions-result", tried?.failed && "actions-result-failed")}>{tried?.text ?? ""}</pre>
      </Field>
    </>
  );
}

function ActionsTab({ actions, scripts }: { actions: Action[]; scripts: Script[] }) {
  const { t, td } = useT();
  const { notify, showError, confirm } = useApp();
  const [id, setId] = useState<number | undefined>(undefined);
  const [name, setName] = useState("");
  const [steps, setSteps] = useState<Step[]>([]);
  const [sample, setSample] = useState("");

  const kept = actions.find((action) => action.id === id);
  const changed = kept === undefined ? name !== "" || steps.length > 0 : kept.name !== name || !sameSteps(kept.steps, steps);
  const ready = stepsReady(steps);

  const open = (action: Action | undefined) => {
    setId(action?.id);
    setName(action?.name ?? "");
    setSteps(action?.steps ?? []);
  };

  const tried = useTried(
    ready && sample !== "" ? () => api.stepsTry(sample, steps) : null,
    JSON.stringify([ready, sample, steps]),
  );

  const kinds: Option<string>[] = [
    ...SIMPLE_TRANSFORMS.map((kind) => ({ value: kind as string, label: td(`transform.${kind}`) })),
    { value: "regexReplace", label: t("transform.regexReplace") },
    ...scripts.map((script) => ({ value: `script:${script.id}`, label: t("actions.scriptStep", { name: script.name }) })),
  ];

  const setStep = (index: number, step: Step) => setSteps(steps.map((current, at) => (at === index ? step : current)));

  const save = () =>
    void api
      .actionSave({ id, name, steps })
      .then((saved) => {
        open(saved);
        notify(t("common.saved"));
      })
      .catch(showError);

  const remove = async (action: Action) => {
    const agreed = await confirm({
      title: t("actions.delete"),
      text: t("actions.deleteText", { name: action.name }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (agreed) {
      api
        .actionDelete(action.id)
        .then(() => open(undefined))
        .catch(showError);
    }
  };

  return (
    <div className="split">
      <div className="split-list">
        <Button className="btn-with-icon" onClick={() => open(undefined)}>
          <PlusIcon />
          {t("actions.new")}
        </Button>
        <div className="split-items">
          {actions.map((action) => (
            <button
              key={action.id}
              type="button"
              className={cx("split-item", action.id === id && "split-item-active")}
              onClick={() => open(action)}
            >
              <span className="split-item-title">{action.name}</span>
              <span className="split-item-meta">{t("actions.stepCount", { count: action.steps.length })}</span>
            </button>
          ))}
          {actions.length === 0 ? <EmptyState title={t("actions.empty")} text={t("actions.emptyHint")} /> : null}
        </div>
      </div>

      <div className="split-editor section">
        <Field label={t("common.name")}>
          <TextInput wide value={name} onChange={setName} />
        </Field>
        <Field label={t("actions.steps")}>
          <div className="stack actions-steps">
            {steps.map((step, index) => (
              <div key={index} className="actions-step">
                <span className="actions-step-no">{index + 1}</span>
                <Select
                  value={kindOf(step)}
                  options={kinds}
                  onChange={(kind) => {
                    const next = stepOf(kind);
                    if (next !== null) {
                      setStep(index, next);
                    }
                  }}
                />
                {"pattern" in step ? (
                  <>
                    <TextInput
                      value={step.pattern}
                      invalid={step.pattern === ""}
                      placeholder={t("actions.pattern")}
                      aria-label={t("actions.pattern")}
                      spellCheck={false}
                      onChange={(pattern) => setStep(index, { ...step, pattern })}
                    />
                    <TextInput
                      value={step.replacement}
                      placeholder={t("actions.replacement")}
                      aria-label={t("actions.replacement")}
                      spellCheck={false}
                      onChange={(replacement) => setStep(index, { ...step, replacement })}
                    />
                  </>
                ) : null}
                <span className="actions-step-tools">
                  <IconButton
                    label={t("actions.moveUp")}
                    variant="ghost"
                    disabled={index === 0}
                    onClick={() => setSteps(moveStep(steps, index, -1))}
                  >
                    <UpIcon />
                  </IconButton>
                  <IconButton
                    label={t("actions.moveDown")}
                    variant="ghost"
                    disabled={index === steps.length - 1}
                    onClick={() => setSteps(moveStep(steps, index, 1))}
                  >
                    <DownIcon />
                  </IconButton>
                  <IconButton
                    label={t("common.remove")}
                    variant="ghost"
                    onClick={() => setSteps(steps.filter((_, at) => at !== index))}
                  >
                    <TrashIcon />
                  </IconButton>
                </span>
              </div>
            ))}
            <div>
              <Button small className="btn-with-icon" onClick={() => setSteps([...steps, { kind: "trim" }])}>
                <PlusIcon />
                {t("actions.addStep")}
              </Button>
            </div>
          </div>
        </Field>
        <TryOut sample={sample} onSample={setSample} tried={tried} />
        <div className="split-foot">
          {kept ? (
            <Button variant="danger" onClick={() => void remove(kept)}>
              {t("common.delete")}
            </Button>
          ) : null}
          <Button variant="primary" disabled={!changed || !ready || name.trim() === ""} onClick={save}>
            {t("common.save")}
          </Button>
        </div>
      </div>
    </div>
  );
}

function ScriptsTab({ scripts }: { scripts: Script[] }) {
  const { t } = useT();
  const { notify, showError, confirm } = useApp();
  const [id, setId] = useState<number | undefined>(undefined);
  const [name, setName] = useState("");
  const [source, setSource] = useState(SCRIPT_TEMPLATE);
  const [sample, setSample] = useState("");

  const kept = scripts.find((script) => script.id === id);
  const changed = kept === undefined ? name !== "" || source !== SCRIPT_TEMPLATE : kept.name !== name || kept.source !== source;

  const open = (script: Script | undefined) => {
    setId(script?.id);
    setName(script?.name ?? "");
    setSource(script?.source ?? SCRIPT_TEMPLATE);
  };

  const tried = useTried(
    sample !== "" && source.trim() !== "" ? () => api.scriptTry(source, sample) : null,
    JSON.stringify([sample, source]),
  );

  const save = () =>
    void api
      .scriptSave({ id, name, source })
      .then((saved) => {
        open(saved);
        notify(t("common.saved"));
      })
      .catch(showError);

  const remove = async (script: Script) => {
    const agreed = await confirm({
      title: t("scripts.delete"),
      text: t("scripts.deleteText", { name: script.name }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (agreed) {
      api
        .scriptDelete(script.id)
        .then(() => open(undefined))
        .catch(showError);
    }
  };

  return (
    <div className="split">
      <div className="split-list">
        <Button className="btn-with-icon" onClick={() => open(undefined)}>
          <PlusIcon />
          {t("scripts.new")}
        </Button>
        <div className="split-items">
          {scripts.map((script) => (
            <button
              key={script.id}
              type="button"
              className={cx("split-item", script.id === id && "split-item-active")}
              onClick={() => open(script)}
            >
              <span className="split-item-title">{script.name}</span>
            </button>
          ))}
          {scripts.length === 0 ? <EmptyState title={t("scripts.empty")} text={t("scripts.emptyHint")} /> : null}
        </div>
      </div>

      <div className="split-editor section">
        <Field label={t("common.name")}>
          <TextInput wide value={name} onChange={setName} />
        </Field>
        <Field label={t("scripts.source")} hint={t("scripts.hint")}>
          <TextArea value={source} onChange={setSource} rows={12} mono />
        </Field>
        <TryOut sample={sample} onSample={setSample} tried={tried} />
        <div className="split-foot">
          {kept ? (
            <Button variant="danger" onClick={() => void remove(kept)}>
              {t("common.delete")}
            </Button>
          ) : null}
          <Button variant="primary" disabled={!changed || name.trim() === "" || source.trim() === ""} onClick={save}>
            {t("common.save")}
          </Button>
        </div>
      </div>
    </div>
  );
}

export default function ActionsPage() {
  const { t } = useT();
  const { showError } = useApp();
  const [tab, setTab] = useState<"actions" | "scripts">("actions");
  const [actions, setActions] = useState<Action[]>([]);
  const [scripts, setScripts] = useState<Script[]>([]);

  const loadActions = useCallback(() => void api.actionsList().then(setActions).catch(showError), [showError]);
  const loadScripts = useCallback(() => void api.scriptsList().then(setScripts).catch(showError), [showError]);

  useEffect(() => {
    loadActions();
    loadScripts();
  }, [loadActions, loadScripts]);

  useAppEvent("library:changed", (part) => {
    if (part === "actions") {
      loadActions();
    } else if (part === "scripts") {
      loadScripts();
    }
  });

  return (
    <PageFrame title={t("nav.actions")}>
      <Tabs
        value={tab}
        options={[
          { value: "actions", label: t("nav.actions") },
          { value: "scripts", label: t("scripts.title") },
        ]}
        onChange={setTab}
      />
      {/* Both stay mounted: what is being written in one is kept while the other is looked at. */}
      <div className="actions-tab" hidden={tab !== "actions"}>
        <ActionsTab actions={actions} scripts={scripts} />
      </div>
      <div className="actions-tab" hidden={tab !== "scripts"}>
        <ScriptsTab scripts={scripts} />
      </div>
    </PageFrame>
  );
}
