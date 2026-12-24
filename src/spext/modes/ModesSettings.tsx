// 设置里的「模式」页：模式的增、删、改、排序、启用和停用，每个模式一组快捷键。
// 后端见 src-tauri/src/spext/modes.rs；设计见 docs/m1.md 工作包 3。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { ArrowDown, ArrowUp, Plus, Trash2 } from "lucide-react";
import type { Mode, ShortcutActivation } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { useSettings } from "@/hooks/useSettings";
import { Button } from "@/components/ui/Button";
import { Dropdown } from "@/components/ui/Dropdown";
import { Input } from "@/components/ui/Input";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Switch } from "@/components/ui/Switch";
import { RouteSelect } from "@/spext/asr/RouteSelect";
import { useEngineSettings, useGateway } from "@/spext/asr/useGateway";
import { TargetLanguageSelect } from "@/spext/translate/TargetLanguageSelect";
import { TranslateSettings } from "@/spext/translate/TranslateSettings";
import { targetLabel } from "@/spext/translate/languages";
import { ModeShortcut } from "./ModeShortcut";
import { useModesStore } from "./modesStore";
import { usesOwnPrompt } from "./ownPrompt";

const FOLLOW = "follow";
const MAX_NAME_CHARS = 40;

/** 进入页面时读一次模式。 */
const useLoadedModes = () => {
  const store = useModesStore();
  const load = useModesStore((s) => s.load);
  useEffect(() => {
    void load();
  }, [load]);
  return store;
};

const activationLabelKey: Record<ShortcutActivation, string> = {
  hold_or_toggle: "settings.general.shortcutActivation.options.holdOrToggle",
  push_to_talk: "settings.general.shortcutActivation.options.pushToTalk",
  toggle: "settings.general.shortcutActivation.options.toggle",
};

const IconAction: React.FC<{
  label: string;
  onClick: () => void;
  disabled?: boolean;
  danger?: boolean;
  children: React.ReactNode;
}> = ({ label, onClick, disabled, danger, children }) => (
  <button
    type="button"
    title={label}
    aria-label={label}
    onClick={onClick}
    disabled={disabled}
    className={`p-1.5 rounded-md border border-transparent transition-colors disabled:opacity-30 disabled:cursor-not-allowed cursor-pointer ${
      danger
        ? "text-ink-3 hover:text-error hover:border-error/40"
        : "text-ink-3 hover:text-text hover:border-line-strong"
    }`}
  >
    {children}
  </button>
);

interface ModeCardProps {
  mode: Mode;
  index: number;
  count: number;
  llmReady: boolean;
}

const ModeCard: React.FC<ModeCardProps> = ({
  mode,
  index,
  count,
  llmReady,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting } = useSettings();
  const { update, remove, move } = useModesStore();
  const { gateway, showLlm } = useEngineSettings();
  const [draftName, setDraftName] = useState(mode.name);
  const [confirmDelete, setConfirmDelete] = useState(false);

  useEffect(() => setDraftName(mode.name), [mode.name]);
  useEffect(() => {
    if (!confirmDelete) return;
    const timer = setTimeout(() => setConfirmDelete(false), 3000);
    return () => clearTimeout(timer);
  }, [confirmDelete]);

  const report = (error: string | null) => {
    if (error)
      notify({ title: t("spext.modes.errors.save", { error: String(error) }) });
  };
  const save = async (changes: Partial<Mode>) =>
    report(await update({ ...mode, ...changes }));

  const commitName = () => {
    const name = draftName.trim();
    if (!name) {
      setDraftName(mode.name);
      return;
    }
    if (name !== mode.name) void save({ name });
  };

  const enabled = mode.enabled ?? true;
  const target = mode.target_language ?? null;
  // 翻译模式一定经过 LLM（后端也这么存）
  const postProcess = (mode.post_process ?? false) || target !== null;
  const globalActivation = (getSetting("shortcut_activation") ??
    "hold_or_toggle") as ShortcutActivation;
  const activationOptions = [
    {
      value: FOLLOW,
      label: t("spext.modes.activation.follow", {
        current: t(activationLabelKey[globalActivation]),
      }),
    },
    ...(Object.keys(activationLabelKey) as ShortcutActivation[]).map(
      (value) => ({
        value,
        label: t(activationLabelKey[value]),
        description: t(
          `settings.general.shortcutActivation.descriptions.${value}`,
        ),
      }),
    ),
  ];

  const prompts = getSetting("post_process_prompts") ?? [];
  const selectedPromptId = getSetting("post_process_selected_prompt_id");
  const selectedPrompt = prompts.find((p) => p.id === selectedPromptId);
  const promptOptions = [
    {
      value: FOLLOW,
      label: t("spext.modes.prompt.follow", {
        name: selectedPrompt?.name ?? t("spext.modes.prompt.none"),
      }),
    },
    ...prompts.map((p) => ({ value: p.id, label: p.name })),
  ];
  const promptValue =
    mode.prompt_id && prompts.some((p) => p.id === mode.prompt_id)
      ? mode.prompt_id
      : FOLLOW;

  const needsLlm = !gateway || usesOwnPrompt(mode, prompts, selectedPromptId);
  const llmSwitchOn = getSetting("post_process_enabled") ?? false;
  const hint = !postProcess
    ? null
    : !llmSwitchOn
      ? "switchOff"
      : needsLlm && !llmReady
        ? "notConfigured"
        : null;

  return (
    <SettingsGroup>
      <div
        className={`flex items-center gap-2 px-4 py-2 ${enabled ? "" : "opacity-60"}`}
      >
        <Input
          value={draftName}
          maxLength={MAX_NAME_CHARS}
          onChange={(e) => setDraftName(e.target.value)}
          onBlur={commitName}
          onKeyDown={(e) => {
            if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            if (e.key === "Escape") setDraftName(mode.name);
          }}
          aria-label={t("spext.modes.name")}
          className="flex-1 min-w-0 font-medium"
        />
        <IconAction
          label={t("spext.modes.moveUp")}
          onClick={async () => report(await move(mode.id, -1))}
          disabled={index === 0}
        >
          <ArrowUp width={16} height={16} />
        </IconAction>
        <IconAction
          label={t("spext.modes.moveDown")}
          onClick={async () => report(await move(mode.id, 1))}
          disabled={index === count - 1}
        >
          <ArrowDown width={16} height={16} />
        </IconAction>
        {confirmDelete ? (
          <Button
            variant="danger"
            size="sm"
            onClick={async () => report(await remove(mode.id))}
          >
            {t("spext.modes.confirmDelete")}
          </Button>
        ) : (
          <IconAction
            label={
              count <= 1 ? t("spext.modes.lastMode") : t("spext.modes.delete")
            }
            onClick={() => setConfirmDelete(true)}
            disabled={count <= 1}
            danger
          >
            <Trash2 width={16} height={16} />
          </IconAction>
        )}
        <Switch
          checked={enabled}
          onChange={(checked) => void save({ enabled: checked })}
          ariaLabel={t("spext.modes.enabled")}
        />
      </div>
      <SettingContainer
        title={t("spext.modes.shortcut.title")}
        description={t("spext.modes.shortcut.description")}
        grouped
        layout="horizontal"
        disabled={!enabled}
      >
        <ModeShortcut modeId={mode.id} modeName={mode.name} />
      </SettingContainer>
      <SettingContainer
        title={t("settings.general.shortcutActivation.title")}
        description={t("spext.modes.activation.description")}
        grouped
        disabled={!enabled}
      >
        <Dropdown
          options={activationOptions}
          menuClassName="right-0 w-80 max-w-[calc(100vw-2rem)]"
          selectedValue={mode.activation ?? FOLLOW}
          onSelect={(value) =>
            void save({
              activation:
                value === FOLLOW ? null : (value as ShortcutActivation),
            })
          }
        />
      </SettingContainer>
      {/* 启用了自建服务时所有模式都用它 */}
      {!gateway && (
        <SettingContainer
          title={t("spext.asr.route.modeTitle")}
          description={t("spext.asr.route.modeDescription")}
          grouped
          disabled={!enabled}
        >
          <RouteSelect
            allowFollow
            value={mode.model ?? null}
            onChange={(route) => save({ model: route })}
            disabled={!enabled}
          />
        </SettingContainer>
      )}
      <SettingContainer
        title={t("spext.translate.mode.title")}
        description={t("spext.translate.mode.description")}
        grouped
        disabled={!enabled}
      >
        <TargetLanguageSelect
          allowNone
          value={target}
          disabled={!enabled}
          onChange={(value) => void save({ target_language: value })}
        />
      </SettingContainer>
      {target === null && (
        <SettingContainer
          title={t(
            gateway
              ? "spext.asr.gateway.correct"
              : "spext.modes.postProcess.title",
          )}
          description={t(
            gateway
              ? "spext.asr.gateway.correctDescription"
              : "spext.modes.postProcess.description",
          )}
          grouped
          disabled={!enabled}
        >
          <Switch
            checked={postProcess}
            onChange={(checked) => void save({ post_process: checked })}
            ariaLabel={t("spext.modes.postProcess.title")}
          />
        </SettingContainer>
      )}
      {postProcess && target === null && showLlm && (
        <SettingContainer
          title={t("spext.modes.prompt.title")}
          description={t("spext.modes.prompt.description")}
          grouped
          disabled={!enabled}
        >
          <Dropdown
            options={promptOptions}
            menuClassName="right-0 w-80 max-w-[calc(100vw-2rem)]"
            selectedValue={promptValue}
            onSelect={(value) =>
              void save({ prompt_id: value === FOLLOW ? null : value })
            }
          />
        </SettingContainer>
      )}
      {hint && (
        <div className="flex items-center justify-between gap-3 px-4 py-2 text-xs text-warning">
          <span>{t(`spext.modes.hints.${hint}`)}</span>
          {hint === "switchOff" && (
            <Button
              variant="secondary"
              size="sm"
              onClick={() => updateSetting("post_process_enabled", true)}
            >
              {t("spext.modes.hints.turnOn")}
            </Button>
          )}
        </div>
      )}
    </SettingsGroup>
  );
};

export const ModesSettings: React.FC = () => {
  const { t } = useTranslation();
  const { modes, loaded, llmReady, create } = useLoadedModes();
  const [creating, setCreating] = useState(false);

  const addMode = async () => {
    setCreating(true);
    const result = await create(t("spext.modes.newName"));
    setCreating(false);
    if (typeof result === "string")
      notify({ title: t("spext.modes.errors.save", { error: result }) });
  };

  return (
    <div className="max-w-3xl w-full mx-auto space-y-4">
      <div className="px-4">
        <h2 className="text-xs font-medium text-ink-3 uppercase tracking-wide">
          {t("spext.modes.title")}
        </h2>
        <p className="text-xs text-ink-3 mt-1">
          {t("spext.modes.description")}
        </p>
      </div>
      {loaded &&
        modes.map((mode, index) => (
          <ModeCard
            key={mode.id}
            mode={mode}
            index={index}
            count={modes.length}
            llmReady={llmReady}
          />
        ))}
      <div className="px-4">
        <Button
          variant="secondary"
          size="md"
          onClick={addMode}
          disabled={!loaded || creating}
          className="inline-flex items-center gap-1"
        >
          <Plus width={16} height={16} />
          {t("spext.modes.add")}
        </Button>
      </div>
      <TranslateSettings />
    </div>
  );
};

interface ModeShortcutListProps {
  /** 只列出开了 LLM 后处理的模式（「后处理」页用）。 */
  postProcessOnly?: boolean;
}

/** 通用页、后处理页里的快捷键列表：每个启用的模式一行，可以直接改快捷键。 */
export const ModeShortcutList: React.FC<ModeShortcutListProps> = ({
  postProcessOnly = false,
}) => {
  const { t } = useTranslation();
  const { modes, loaded } = useLoadedModes();
  const gateway = useGateway();
  const shown = modes.filter(
    (m) =>
      (m.enabled ?? true) &&
      (!postProcessOnly || m.post_process || m.target_language),
  );
  if (!loaded) return null;
  if (shown.length === 0)
    return (
      <div className="px-4 py-3 text-sm text-ink-3">
        {t(
          postProcessOnly
            ? "spext.modes.list.noPostProcess"
            : "spext.modes.list.none",
        )}
      </div>
    );
  return (
    <>
      {shown.map((mode) => (
        <SettingContainer
          key={mode.id}
          title={mode.name}
          description={
            mode.target_language
              ? t("spext.translate.mode.list", {
                  lang: targetLabel(t, mode.target_language),
                })
              : t(
                  !mode.post_process
                    ? "spext.modes.list.raw"
                    : gateway
                      ? "spext.modes.list.corrected"
                      : "spext.modes.list.withPostProcess",
                )
          }
          grouped
          layout="horizontal"
        >
          <ModeShortcut modeId={mode.id} modeName={mode.name} />
        </SettingContainer>
      ))}
    </>
  );
};
