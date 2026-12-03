// Tags: the labels given to entries, renamed and removed in one place.

import { useCallback, useEffect, useState } from "react";
import { api } from "../../api";
import { useAppEvent } from "../../api/events";
import { useApp } from "../../app/context";
import { useT } from "../../i18n";
import type { Tag } from "../../types";
import { Button, EmptyState, PageFrame, Section, TextInput } from "../../ui";
import "./tags.css";

function TagRow({ tag }: { tag: Tag }) {
  const { t } = useT();
  const { showError, confirm } = useApp();
  const [name, setName] = useState(tag.name);

  useEffect(() => setName(tag.name), [tag.name]);

  const rename = () => {
    if (name.trim() === "" || name === tag.name) {
      setName(tag.name);
      return;
    }
    api.tagRename(tag.id, name).catch((error: unknown) => {
      setName(tag.name);
      showError(error);
    });
  };

  const remove = async () => {
    const agreed = await confirm({
      title: t("tags.delete"),
      text: t("tags.deleteText", { name: tag.name, count: tag.count }),
      confirmLabel: t("common.delete"),
      danger: true,
    });
    if (agreed) {
      api.tagDelete(tag.id).catch(showError);
    }
  };

  return (
    <li className="tags-row">
      <span className="tags-hash">#</span>
      <TextInput
        wide
        value={name}
        onChange={setName}
        aria-label={t("common.name")}
        onBlur={rename}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.currentTarget.blur();
          } else if (event.key === "Escape") {
            setName(tag.name);
          }
        }}
      />
      <span className="tags-count">{t("tags.entries", { count: tag.count })}</span>
      <Button small variant="danger" onClick={() => void remove()}>
        {t("common.delete")}
      </Button>
    </li>
  );
}

export default function TagsPage() {
  const { t } = useT();
  const { showError } = useApp();
  const [tags, setTags] = useState<Tag[]>([]);

  const load = useCallback(() => void api.tagsList().then(setTags).catch(showError), [showError]);
  useEffect(load, [load]);
  useAppEvent("library:changed", (part) => {
    if (part === "tags") {
      load();
    }
  });

  return (
    <PageFrame title={t("nav.tags")}>
      {tags.length === 0 ? (
        <EmptyState title={t("tags.empty")} text={t("tags.emptyHint")} />
      ) : (
        <Section>
          <p className="field-hint">{t("tags.hint")}</p>
          <ul className="tags-list">
            {tags.map((tag) => (
              <TagRow key={tag.id} tag={tag} />
            ))}
          </ul>
        </Section>
      )}
    </PageFrame>
  );
}
