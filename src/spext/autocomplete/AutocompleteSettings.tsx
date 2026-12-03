// 设置里的「联想补全」页：总开关、续写模型的下载和选择、置信度门槛、个人数据开关（M3 工作包 1），
// 「在别的应用里」一组（接受键、停顿、不工作的应用、权限、诊断，工作包 2，见 AssistSettings.tsx），
// 以及一个「试一试」框（调试命令 autocomplete_debug，和真正的联想走同一条路径）。
// 后端见 src-tauri/src/spext/autocomplete.rs 和 assist.rs；设计和实测见 docs/m3.md。
import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { TextCursorInput } from "lucide-react";
import {
  commands,
  type AutocompleteDebug,
  type AutocompleteSettings as Settings,
  type AutocompleteStatus,
} from "@/bindings";
import { Alert } from "@/components/ui/Alert";
import Badge from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Slider } from "@/components/ui/Slider";
import { Textarea } from "@/components/ui/Textarea";
import { ToggleSwitch } from "@/components/ui/ToggleSwitch";
import { useModelStore } from "@/stores/modelStore";
import { formatBytes, formatMb } from "@/spext/local-llm/useLocalLlm";
import { AssistSettings } from "./AssistSettings";

export { TextCursorInput as AutocompleteSidebarIcon };

const useAutocomplete = () => {
  const [status, setStatus] = useState<AutocompleteStatus | null>(null);
  const [starting, setStarting] = useState<Record<string, true>>({});
  const progress = useModelStore((s) => s.downloadProgress);
  const verifying = useModelStore((s) => s.verifyingModels);

  const refresh = useCallback(async () => {
    const r = await commands.getAutocompleteStatus();
    if (r.status === "ok") setStatus(r.data);
  }, []);

  useEffect(() => {
    void useModelStore.getState().initialize();
    void refresh();
    const unlisten = [
      "model-download-complete",
      "model-download-failed",
      "model-download-cancelled",
    ].map((e) => listen(e, () => void refresh()));
    return () => unlisten.forEach((p) => void p.then((f) => f()));
  }, [refresh]);

  const save = useCallback(
    async (patch: Partial<Settings>) => {
      if (!status) return;
      const next = { ...status.settings, ...patch };
      setStatus({ ...status, settings: next });
      await commands.setAutocompleteSettings(next);
      await refresh();
    },
    [status, refresh],
  );

  const download = useCallback(
    (id: string) => {
      setStarting((s) => ({ ...s, [id]: true }));
      void commands.downloadAutocompleteModel(id).finally(() => {
        setStarting((s) => {
          const next = { ...s };
          delete next[id];
          return next;
        });
        void refresh();
      });
    },
    [refresh],
  );

  return {
    status,
    save,
    download,
    cancel: (id: string) => void commands.cancelAutocompleteDownload(id),
    remove: async (id: string) => {
      await commands.deleteAutocompleteModel(id);
      await refresh();
    },
    downloading: (id: string) =>
      Boolean(starting[id]) || id in progress || Boolean(verifying[id]),
    percent: (id: string) => Math.floor(progress[id]?.percentage ?? 0),
    verifying: (id: string) => Boolean(verifying[id]),
  };
};

const TryIt: React.FC<{ ready: boolean }> = ({ ready }) => {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [result, setResult] = useState<AutocompleteDebug | null>(null);
  const [error, setError] = useState("");

  const run = async () => {
    setBusy(true);
    setError("");
    const r = await commands.autocompleteDebug(text, null);
    setBusy(false);
    if (r.status === "ok") setResult(r.data);
    else setError(r.error);
  };

  const ms = (v: number | null | undefined) =>
    v == null ? "—" : `${Math.round(v)} ms`;

  return (
    <SettingContainer
      title={t("spext.autocomplete.try.title")}
      description={t("spext.autocomplete.try.description")}
      descriptionMode="inline"
      layout="stacked"
      grouped={true}
    >
      <div className="flex flex-col gap-2">
        <Textarea
          variant="compact"
          value={text}
          placeholder={t("spext.autocomplete.try.placeholder")}
          onChange={(e) => setText(e.target.value)}
        />
        <div>
          <Button
            variant="secondary"
            size="sm"
            disabled={!ready || busy || !text.trim()}
            onClick={() => void run()}
          >
            {busy
              ? t("spext.autocomplete.try.running")
              : t("spext.autocomplete.try.run")}
          </Button>
        </div>
        {error && (
          <Alert variant="error" contained>
            {error}
          </Alert>
        )}
        {result && (
          <div className="flex flex-col gap-1 text-sm">
            <div>
              <span>{text}</span>
              {result.text ? (
                <span className="text-ink-3">{result.text}</span>
              ) : (
                <span className="text-ink-3 italic">
                  {" "}
                  {t("spext.autocomplete.try.hidden", {
                    reason: t(
                      `spext.autocomplete.reasons.${result.reason ?? "error"}`,
                    ),
                  })}
                </span>
              )}
            </div>
            {result.words.length > 1 && (
              <div className="text-xs text-ink-3">
                {t("spext.autocomplete.try.words", {
                  words: result.words.map((w) => `「${w}」`).join(""),
                })}
              </div>
            )}
            <div className="text-xs text-ink-3">
              {t("spext.autocomplete.try.stats", {
                confidence:
                  result.confidence == null
                    ? "—"
                    : result.confidence.toFixed(2),
                total: ms(result.timings.total_ms),
                first: ms(result.timings.first_piece_ms),
                model: result.model || "—",
              })}
            </div>
            {result.raw && (
              <div className="text-xs text-ink-3">
                {t("spext.autocomplete.try.raw", { raw: result.raw })}
              </div>
            )}
            {result.history.length > 0 && (
              <div className="text-xs text-ink-3">
                {t("spext.autocomplete.try.personal", {
                  items: [...result.terms, ...result.history].join("；"),
                })}
              </div>
            )}
          </div>
        )}
      </div>
    </SettingContainer>
  );
};

export const AutocompleteSettingsPage: React.FC = () => {
  const { t } = useTranslation();
  const ac = useAutocomplete();
  const status = ac.status;
  if (!status) return null;
  const s = status.settings;
  const ready = status.available && status.active_model != null;

  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      <SettingsGroup title={t("spext.autocomplete.title")}>
        <ToggleSwitch
          checked={s.enabled}
          onChange={(v) => void ac.save({ enabled: v })}
          label={t("spext.autocomplete.enabled.label")}
          description={t("spext.autocomplete.enabled.description")}
          descriptionMode="inline"
          grouped={true}
        />
        <SettingContainer
          title={t("spext.autocomplete.models.title")}
          description={t("spext.autocomplete.models.description")}
          descriptionMode="tooltip"
          layout="stacked"
          grouped={true}
        >
          <div className="flex flex-col gap-3">
            {!status.available && (
              <Alert variant="warning" contained>
                {t("spext.autocomplete.unavailable")}
              </Alert>
            )}
            <div className="text-sm text-ink-3">
              {t(`spext.autocomplete.reason.${status.reason}`)}
            </div>
            {status.models.map((m) => {
              const inUse = status.active_model === m.id;
              const busy = ac.downloading(m.id);
              return (
                <div
                  key={m.id}
                  className="flex items-center justify-between gap-3 rounded-lg border border-line px-3 py-2"
                >
                  <div className="min-w-0">
                    <div className="flex items-center gap-2 text-sm font-semibold">
                      {m.name}
                      {status.recommended === m.id && (
                        <Badge variant="primary">
                          {t("spext.localLlm.recommended")}
                        </Badge>
                      )}
                      {inUse && (
                        <Badge variant="secondary">
                          {t("spext.localLlm.inUse")}
                        </Badge>
                      )}
                    </div>
                    <div className="text-xs text-ink-3">
                      {t("spext.localLlm.size", {
                        size: formatBytes(m.size_bytes),
                        memory: formatMb(m.memory_mb),
                      })}
                    </div>
                    <div className="text-xs text-ink-3">
                      {t("spext.localLlm.source", {
                        repo: m.repo,
                        license: m.license,
                      })}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    {busy ? (
                      <>
                        <span className="text-xs text-ink-3">
                          {ac.verifying(m.id)
                            ? t("spext.localLlm.verifying")
                            : t("spext.localLlm.downloading", {
                                percent: String(ac.percent(m.id)),
                              })}
                        </span>
                        <Button
                          variant="secondary"
                          size="sm"
                          onClick={() => ac.cancel(m.id)}
                        >
                          {t("spext.localLlm.cancel")}
                        </Button>
                      </>
                    ) : m.downloaded ? (
                      <>
                        {!inUse && (
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={() => void ac.save({ model: m.id })}
                          >
                            {t("spext.localLlm.use")}
                          </Button>
                        )}
                        <Button
                          variant="danger-ghost"
                          size="sm"
                          onClick={() => void ac.remove(m.id)}
                        >
                          {t("spext.localLlm.delete")}
                        </Button>
                      </>
                    ) : (
                      <Button
                        variant="secondary"
                        size="sm"
                        disabled={!status.available}
                        onClick={() => ac.download(m.id)}
                      >
                        {t("spext.localLlm.download")}
                      </Button>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        </SettingContainer>
        <Slider
          value={s.threshold_custom ? s.threshold : status.default_threshold}
          onChange={(v) =>
            void ac.save({ threshold: v, threshold_custom: true })
          }
          min={0}
          max={0.8}
          step={0.05}
          label={t("spext.autocomplete.threshold.label")}
          description={t("spext.autocomplete.threshold.description")}
          descriptionMode="tooltip"
          grouped={true}
          formatValue={(v) => v.toFixed(2)}
          onReset={() =>
            void ac.save({
              threshold: status.default_threshold,
              threshold_custom: false,
            })
          }
        />
        <ToggleSwitch
          checked={s.personal}
          onChange={(v) => void ac.save({ personal: v })}
          label={t("spext.autocomplete.personal.label")}
          description={t("spext.autocomplete.personal.description", {
            n: String(status.history_sentences),
          })}
          descriptionMode="tooltip"
          grouped={true}
        />
      </SettingsGroup>
      <AssistSettings settings={s} save={ac.save} />
      <SettingsGroup title={t("spext.autocomplete.try.group")}>
        <TryIt ready={ready} />
      </SettingsGroup>
    </div>
  );
};
