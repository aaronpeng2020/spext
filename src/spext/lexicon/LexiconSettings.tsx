// 设置里的「词库」页：个人词库的词条和改正对的查看、搜索、增删改，从历史生成词库，从修改中学习（工作包 2），导入导出。
// 后端见 src-tauri/src/spext/lexicon.rs，逻辑在 crates/spext-core/src/lexicon/；设计见 docs/m2.md。
import React, { useCallback, useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Check, Pencil, Trash2, X } from "lucide-react";
import {
  commands,
  type LexiconPair,
  type LexiconSettings as Settings,
  type LexiconTerm,
  type LexiconView,
} from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Switch } from "@/components/ui/Switch";
import { ModeShortcut } from "@/spext/modes/ModeShortcut";

/** 列表里一次最多显示几个词（搜索可以找到其余的）。 */
const PAGE = 200;

/** 和后端 spext::fix::BINDING_ID 一致。 */
export const FIX_LAST_BINDING = "spext_fix_last";

const errorText = (t: TFunction, code: string) => {
  const key = `spext.lexicon.errors.${code}`;
  const text = t(key);
  return text === key ? t("spext.lexicon.errors.db") : text;
};

const IconButton: React.FC<{
  label: string;
  onClick: () => void;
  children: React.ReactNode;
}> = ({ label, onClick, children }) => (
  <button
    type="button"
    title={label}
    aria-label={label}
    onClick={onClick}
    className="p-1 rounded text-ink-3 hover:text-ink-1 hover:bg-mid-gray/20 cursor-pointer"
  >
    {children}
  </button>
);

const TermRow: React.FC<{
  term: LexiconTerm;
  onSave: (id: string, text: string) => Promise<boolean>;
  onDelete: (id: string) => void;
}> = ({ term, onSave, onDelete }) => {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const [text, setText] = useState(term.term);

  return (
    <div className="flex items-center gap-2 px-4 py-1.5 text-sm">
      {editing ? (
        <Input
          variant="compact"
          className="flex-1"
          value={text}
          autoFocus
          aria-label={t("spext.lexicon.terms.edit")}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={async (e) => {
            if (e.key === "Enter" && (await onSave(term.id, text)))
              setEditing(false);
            if (e.key === "Escape") setEditing(false);
          }}
        />
      ) : (
        <div className="flex-1 min-w-0">
          <span className="text-ink-1">{term.term}</span>
          {term.pinyin && term.pinyin !== term.term.toLowerCase() && (
            <span className="ms-2 text-xs text-ink-3">{term.pinyin}</span>
          )}
        </div>
      )}
      <span className="text-xs text-ink-3 w-20 text-end">
        {t(`spext.lexicon.source.${term.source}`)}
      </span>
      <span className="text-xs text-ink-3 w-16 text-end">
        {t("spext.lexicon.terms.uses", { count: term.uses })}
      </span>
      {editing ? (
        <>
          <IconButton
            label={t("spext.lexicon.save")}
            onClick={async () => {
              if (await onSave(term.id, text)) setEditing(false);
            }}
          >
            <Check width={14} height={14} />
          </IconButton>
          <IconButton
            label={t("spext.lexicon.cancel")}
            onClick={() => {
              setText(term.term);
              setEditing(false);
            }}
          >
            <X width={14} height={14} />
          </IconButton>
        </>
      ) : (
        <>
          <IconButton
            label={t("spext.lexicon.terms.edit")}
            onClick={() => setEditing(true)}
          >
            <Pencil width={14} height={14} />
          </IconButton>
          <IconButton
            label={t("spext.lexicon.delete")}
            onClick={() => onDelete(term.id)}
          >
            <Trash2 width={14} height={14} />
          </IconButton>
        </>
      )}
    </div>
  );
};

const STATUS_STYLE: Record<string, string> = {
  replace: "bg-logo-primary/15 text-ink-1",
  hint: "bg-mid-gray/15 text-ink-3",
  contested: "bg-amber-500/10 text-amber-700 dark:text-amber-300",
  blocked: "bg-mid-gray/10 text-ink-3 line-through",
};

const PairStatusBadge: React.FC<{ pair: LexiconPair }> = ({ pair }) => {
  const { t } = useTranslation();
  // 「直接替换」还要看词频等条件（后端的 auto_replace），够了次数但没被提升的显示「只提示」
  const status =
    pair.status === "replace" && !pair.auto_replace ? "hint" : pair.status;
  return (
    <span
      className={`text-xs px-1.5 py-0.5 rounded ${STATUS_STYLE[status] ?? ""}`}
      title={t(`spext.lexicon.status.${status}Hint`)}
    >
      {t(`spext.lexicon.status.${status}`)}
    </span>
  );
};

/** 这一对是怎么学来的：改对、被否定的次数和句子；可以停用。 */
const PairLearning: React.FC<{
  pair: LexiconPair;
  onDisable: (id: string, disabled: boolean) => void;
}> = ({ pair, onDisable }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const hasDetails =
    pair.examples.length > 0 || pair.counter_examples.length > 0;
  return (
    <div className="mt-1 text-xs text-ink-3">
      <div className="flex items-center gap-3">
        {hasDetails && (
          <button
            type="button"
            className="hover:text-logo-primary cursor-pointer"
            onClick={() => setOpen(!open)}
          >
            {t(
              open
                ? "spext.lexicon.pairs.hideDetails"
                : "spext.lexicon.pairs.details",
            )}
          </button>
        )}
        <label className="flex items-center gap-1">
          <input
            type="checkbox"
            checked={pair.disabled}
            onChange={(e) => onDisable(pair.id, e.target.checked)}
          />
          {t("spext.lexicon.pairs.disabled")}
        </label>
      </div>
      {!open && pair.examples.length > 0 && (
        <p className="mt-1 truncate">
          {t("spext.lexicon.pairs.example", { text: pair.examples[0] })}
        </p>
      )}
      {open && (
        <div className="mt-1 space-y-1">
          {pair.examples.length > 0 && (
            <div>
              <p>{t("spext.lexicon.pairs.examples", { count: pair.count })}</p>
              <ul className="ms-3 list-disc">
                {pair.examples.map((x, i) => (
                  <li key={`e${i}`}>{x}</li>
                ))}
              </ul>
            </div>
          )}
          {pair.counter_examples.length > 0 && (
            <div>
              <p>
                {t("spext.lexicon.pairs.counterExamples", {
                  count: pair.rejected,
                  right: pair.right,
                  wrong: pair.wrong,
                })}
              </p>
              <ul className="ms-3 list-disc">
                {pair.counter_examples.map((x, i) => (
                  <li key={`c${i}`}>{x}</li>
                ))}
              </ul>
            </div>
          )}
        </div>
      )}
    </div>
  );
};

const PairRow: React.FC<{
  pair: LexiconPair;
  onSave: (p: LexiconPair) => Promise<boolean>;
  onDelete: (id: string) => void;
  onDisable: (id: string, disabled: boolean) => void;
}> = ({ pair, onSave, onDelete, onDisable }) => {
  const { t } = useTranslation();
  const [editing, setEditing] = useState(false);
  const [wrong, setWrong] = useState(pair.wrong);
  const [right, setRight] = useState(pair.right);

  const submit = async () => {
    if (await onSave({ ...pair, wrong, right })) setEditing(false);
  };

  return (
    <div className="px-4 py-1.5 text-sm">
      <div className="flex items-center gap-2">
        {editing ? (
          <div className="flex-1 flex items-center gap-2">
            <Input
              variant="compact"
              className="flex-1"
              value={wrong}
              aria-label={t("spext.lexicon.pairs.wrong")}
              onChange={(e) => setWrong(e.target.value)}
            />
            <span className="text-ink-3">→</span>
            <Input
              variant="compact"
              className="flex-1"
              value={right}
              aria-label={t("spext.lexicon.pairs.right")}
              onChange={(e) => setRight(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void submit();
              }}
            />
          </div>
        ) : (
          <div className="flex-1 min-w-0">
            <span className="text-ink-2 line-through decoration-ink-3/60">
              {pair.wrong}
            </span>
            <span className="mx-2 text-ink-3">→</span>
            <span className="text-ink-1">{pair.right}</span>
          </div>
        )}
        <PairStatusBadge pair={pair} />
        <span className="text-xs text-ink-3 w-24 text-end">
          {t("spext.lexicon.pairs.count", { count: pair.count })}
          {pair.rejected > 0 &&
            ` · ${t("spext.lexicon.pairs.rejected", { count: pair.rejected })}`}
        </span>
        {editing ? (
          <>
            <IconButton
              label={t("spext.lexicon.save")}
              onClick={() => void submit()}
            >
              <Check width={14} height={14} />
            </IconButton>
            <IconButton
              label={t("spext.lexicon.cancel")}
              onClick={() => {
                setWrong(pair.wrong);
                setRight(pair.right);
                setEditing(false);
              }}
            >
              <X width={14} height={14} />
            </IconButton>
          </>
        ) : (
          <>
            <IconButton
              label={t("spext.lexicon.terms.edit")}
              onClick={() => setEditing(true)}
            >
              <Pencil width={14} height={14} />
            </IconButton>
            <IconButton
              label={t("spext.lexicon.delete")}
              onClick={() => onDelete(pair.id)}
            >
              <Trash2 width={14} height={14} />
            </IconButton>
          </>
        )}
      </div>
      <label className="mt-1 flex items-center gap-2 text-xs text-ink-3">
        <input
          type="checkbox"
          checked={pair.confirmed}
          onChange={(e) =>
            void onSave({ ...pair, confirmed: e.target.checked })
          }
        />
        {t("spext.lexicon.pairs.confirmed")}
        <span className="ms-2">
          {t(`spext.lexicon.pairSource.${pair.source}`)}
        </span>
      </label>
      <PairLearning pair={pair} onDisable={onDisable} />
    </div>
  );
};

export const LexiconSettingsPage: React.FC = () => {
  const { t } = useTranslation();
  const [view, setView] = useState<LexiconView | null>(null);
  const [query, setQuery] = useState("");
  const [newTerm, setNewTerm] = useState("");
  const [wrong, setWrong] = useState("");
  const [right, setRight] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [busy, setBusy] = useState(false);
  /** 最近一次整理、导入、导出的结果（显示在页面上；出错走 notify）。 */
  const [status, setStatus] = useState("");

  const load = useCallback(async () => {
    const r = await commands.getLexicon();
    if (r.status === "ok") setView(r.data);
    else notify({ title: errorText(t, r.error) });
  }, [t]);

  useEffect(() => {
    void load();
  }, [load]);

  /** 跑一个命令，失败就提示，成功就重新载入。 */
  const run = async (
    p: Promise<{ status: "ok" } | { status: "error"; error: string }>,
  ) => {
    const r = await p;
    if (r.status === "error") {
      notify({ title: errorText(t, r.error) });
      return false;
    }
    await load();
    return true;
  };

  const setSettings = async (patch: Partial<Settings>) => {
    if (!view) return;
    const r = await commands.setLexiconSettings({
      ...view.settings,
      ...patch,
    });
    if (r.status === "ok") setView({ ...view, settings: r.data });
    else notify({ title: errorText(t, r.error) });
  };

  const terms = useMemo(() => {
    const q = query.trim().toLowerCase().replace(/\s+/g, "");
    const all = view?.terms ?? [];
    if (!q) return all;
    return all.filter(
      (x) =>
        x.term.toLowerCase().replace(/\s+/g, "").includes(q) ||
        x.pinyin.replace(/\s+/g, "").includes(q),
    );
  }, [view, query]);

  const rebuild = async () => {
    setBusy(true);
    const r = await commands.rebuildLexiconFromHistory();
    setBusy(false);
    if (r.status === "ok") {
      setStatus(
        t("spext.lexicon.history.rebuilt", {
          scanned: r.data.scanned,
          added: r.data.added,
        }),
      );
      await load();
    } else notify({ title: errorText(t, r.error) });
  };

  const clearHistory = async () => {
    const r = await commands.clearHistoryLexicon();
    if (r.status === "ok") {
      setStatus(t("spext.lexicon.history.cleared", { count: r.data }));
      await load();
    } else notify({ title: errorText(t, r.error) });
  };

  const doImport = async () => {
    const path = await open({
      multiple: false,
      filters: [{ name: "SPEXT", extensions: ["json", "txt"] }],
    });
    if (typeof path !== "string") return;
    const r = await commands.importLexicon(path);
    if (r.status === "ok") {
      setStatus(
        t("spext.lexicon.io.imported", {
          terms: r.data.terms,
          corrections: r.data.corrections,
          skipped: r.data.skipped,
        }),
      );
      await load();
    } else notify({ title: errorText(t, r.error) });
  };

  const doExport = async (format: "json" | "text") => {
    const ext = format === "json" ? "json" : "txt";
    const path = await save({
      defaultPath: `spext-lexicon.${ext}`,
      filters: [{ name: "SPEXT", extensions: [ext] }],
    });
    if (!path) return;
    const r = await commands.exportLexicon(path, format);
    if (r.status === "ok") setStatus(t("spext.lexicon.io.exported"));
    else notify({ title: errorText(t, r.error) });
  };

  const settings = view?.settings;

  return (
    <div className="max-w-3xl w-full mx-auto space-y-4">
      <div className="px-4">
        <h2 className="text-xs font-medium text-ink-3 uppercase tracking-wide">
          {t("spext.lexicon.title")}
        </h2>
        <p className="text-xs text-ink-3 mt-1">
          {t("spext.lexicon.description")}
        </p>
        {status && (
          <p className="text-xs text-ink-1 mt-2" role="status">
            {status}
          </p>
        )}
      </div>

      <SettingsGroup>
        <SettingContainer
          title={t("spext.lexicon.history.title")}
          description={t("spext.lexicon.history.description")}
          grouped
          layout="horizontal"
        >
          <Switch
            checked={settings?.learn_from_history ?? true}
            onChange={(v) => void setSettings({ learn_from_history: v })}
            ariaLabel={t("spext.lexicon.history.title")}
          />
        </SettingContainer>
        <SettingContainer
          title={t("spext.lexicon.history.rebuild")}
          description={t("spext.lexicon.history.rebuildDescription")}
          grouped
          layout="horizontal"
        >
          <div className="flex gap-2">
            <Button
              variant="secondary"
              size="sm"
              disabled={busy || !settings?.learn_from_history}
              onClick={() => void rebuild()}
            >
              {t("spext.lexicon.history.rebuildButton")}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void clearHistory()}
            >
              {t("spext.lexicon.history.clearButton")}
            </Button>
          </div>
        </SettingContainer>
        <SettingContainer
          title={t("spext.lexicon.hotwords.title")}
          description={t("spext.lexicon.hotwords.description")}
          grouped
          layout="horizontal"
        >
          <Switch
            checked={settings?.hotwords ?? true}
            onChange={(v) => void setSettings({ hotwords: v })}
            ariaLabel={t("spext.lexicon.hotwords.title")}
          />
        </SettingContainer>
        <SettingContainer
          title={t("spext.lexicon.autoReplace.title")}
          description={t("spext.lexicon.autoReplace.description")}
          grouped
          layout="horizontal"
        >
          <Switch
            checked={settings?.auto_replace ?? true}
            onChange={(v) => void setSettings({ auto_replace: v })}
            ariaLabel={t("spext.lexicon.autoReplace.title")}
          />
        </SettingContainer>
        <SettingContainer
          title={t("spext.lexicon.learn.title")}
          description={t("spext.lexicon.learn.description")}
          grouped
          layout="horizontal"
        >
          <Switch
            checked={settings?.learn_from_edits ?? true}
            onChange={(v) => void setSettings({ learn_from_edits: v })}
            ariaLabel={t("spext.lexicon.learn.title")}
          />
        </SettingContainer>
        <SettingContainer
          title={t("spext.lexicon.fixLast.title")}
          description={t("spext.lexicon.fixLast.description")}
          grouped
          layout="horizontal"
        >
          <ModeShortcut
            modeId={FIX_LAST_BINDING}
            modeName={t("spext.lexicon.fixLast.title")}
          />
        </SettingContainer>
        <SettingContainer
          title={t("spext.lexicon.io.title")}
          description={t("spext.lexicon.io.description")}
          grouped
          layout="horizontal"
        >
          <div className="flex gap-2">
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void doImport()}
            >
              {t("spext.lexicon.io.import")}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void doExport("json")}
            >
              {t("spext.lexicon.io.exportJson")}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={() => void doExport("text")}
            >
              {t("spext.lexicon.io.exportText")}
            </Button>
          </div>
        </SettingContainer>
      </SettingsGroup>

      <SettingsGroup title={t("spext.lexicon.pairs.title")}>
        <p className="px-4 pt-2 text-xs text-ink-3">
          {t("spext.lexicon.pairs.description")}
        </p>
        <div className="px-4 py-2 flex items-center gap-2">
          <Input
            variant="compact"
            className="flex-1"
            placeholder={t("spext.lexicon.pairs.wrongPlaceholder")}
            aria-label={t("spext.lexicon.pairs.wrong")}
            value={wrong}
            onChange={(e) => setWrong(e.target.value)}
          />
          <span className="text-ink-3">→</span>
          <Input
            variant="compact"
            className="flex-1"
            placeholder={t("spext.lexicon.pairs.rightPlaceholder")}
            aria-label={t("spext.lexicon.pairs.right")}
            value={right}
            onChange={(e) => setRight(e.target.value)}
          />
          <label className="flex items-center gap-1 text-xs text-ink-3 whitespace-nowrap">
            <input
              type="checkbox"
              checked={confirmed}
              onChange={(e) => setConfirmed(e.target.checked)}
            />
            {t("spext.lexicon.pairs.confirmedShort")}
          </label>
          <Button
            size="sm"
            disabled={!wrong.trim() || !right.trim()}
            onClick={async () => {
              if (await run(commands.addLexiconPair(wrong, right, confirmed))) {
                setWrong("");
                setRight("");
                setConfirmed(false);
              }
            }}
          >
            {t("spext.lexicon.add")}
          </Button>
        </div>
        {(view?.pairs ?? []).map((p) => (
          <PairRow
            key={p.id}
            pair={p}
            onSave={(x) =>
              run(
                commands.updateLexiconPair(x.id, x.wrong, x.right, x.confirmed),
              )
            }
            onDelete={(id) => void run(commands.deleteLexiconPair(id))}
            onDisable={(id, disabled) =>
              void run(commands.setLexiconPairDisabled(id, disabled))
            }
          />
        ))}
        {view && view.pairs.length === 0 && (
          <p className="px-4 pb-2 text-sm text-ink-3">
            {t("spext.lexicon.pairs.empty")}
          </p>
        )}
      </SettingsGroup>

      <SettingsGroup
        title={t("spext.lexicon.terms.title", {
          count: view?.terms.length ?? 0,
        })}
      >
        <div className="px-4 py-2 flex items-center gap-2">
          <Input
            variant="compact"
            className="flex-1"
            placeholder={t("spext.lexicon.terms.addPlaceholder")}
            aria-label={t("spext.lexicon.terms.add")}
            value={newTerm}
            onChange={(e) => setNewTerm(e.target.value)}
            onKeyDown={async (e) => {
              if (e.key === "Enter" && newTerm.trim()) {
                if (await run(commands.addLexiconTerm(newTerm))) setNewTerm("");
              }
            }}
          />
          <Button
            size="sm"
            disabled={!newTerm.trim()}
            onClick={async () => {
              if (await run(commands.addLexiconTerm(newTerm))) setNewTerm("");
            }}
          >
            {t("spext.lexicon.add")}
          </Button>
          <Input
            variant="compact"
            className="w-40"
            placeholder={t("spext.lexicon.terms.search")}
            aria-label={t("spext.lexicon.terms.search")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>
        {view && view.custom_words > 0 && (
          <p className="px-4 text-xs text-ink-3">
            {t("spext.lexicon.terms.customWords", {
              count: view.custom_words,
            })}
          </p>
        )}
        {terms.slice(0, PAGE).map((x) => (
          <TermRow
            key={x.id}
            term={x}
            onSave={(id, text) => run(commands.updateLexiconTerm(id, text))}
            onDelete={(id) => void run(commands.deleteLexiconTerm(id))}
          />
        ))}
        {terms.length > PAGE && (
          <p className="px-4 pb-2 text-xs text-ink-3">
            {t("spext.lexicon.terms.more", { count: terms.length - PAGE })}
          </p>
        )}
        {view && terms.length === 0 && (
          <p className="px-4 pb-2 text-sm text-ink-3">
            {t(
              query
                ? "spext.lexicon.terms.noMatch"
                : "spext.lexicon.terms.empty",
            )}
          </p>
        )}
      </SettingsGroup>
    </div>
  );
};

export { BookA as LexiconSidebarIcon } from "lucide-react";
