// 「联想补全」页里「在别的应用里」一组（M3 工作包 2、3）：权限状态、接受键、停顿时间、不工作的应用、
// 记录接受的联想、网页和 Electron 的选项（只有 macOS），以及诊断面板。
// Windows（工作包 3）是实验性的：没有授权这一步，键名和应用标识按 Windows 显示。
// 后端见 src-tauri/src/spext/assist.rs；设计见 docs/m3.md「工作包 2」「工作包 3」。
import React, { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  commands,
  type AssistState,
  type AutocompleteSettings as Settings,
} from "@/bindings";
import { Alert } from "@/components/ui/Alert";
import Badge from "@/components/ui/Badge";
import { Button } from "@/components/ui/Button";
import { Dropdown } from "@/components/ui/Dropdown";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Slider } from "@/components/ui/Slider";
import { Textarea } from "@/components/ui/Textarea";
import { ToggleSwitch } from "@/components/ui/ToggleSwitch";
import {
  ACCEPT_KEYS,
  WORD_KEYS,
  parseDiagnostics,
  type Diagnostics,
} from "./diagnostics";

/** 和后端 control::DEFAULT_PAUSE_MS / MIN / MAX 一致。 */
const DEFAULT_PAUSE_MS = 200;

const useAssistState = (enabled: boolean) => {
  const [state, setState] = useState<AssistState | null>(null);
  const refresh = useCallback(async () => {
    setState(await commands.getAutocompleteAssist());
  }, []);
  useEffect(() => {
    void refresh();
    // 只查不弹：开着联想时每 2 秒看一次权限和运行状态（用户去系统设置里授权后这里自己变）
    if (!enabled) return;
    const id = window.setInterval(() => void refresh(), 2000);
    return () => window.clearInterval(id);
  }, [enabled, refresh]);
  return { state, refresh };
};

const StatusRow: React.FC<{ state: AssistState; enabled: boolean }> = ({
  state,
  enabled,
}) => {
  const { t } = useTranslation();
  if (!state.supported) {
    return (
      <Alert variant="info" contained>
        {t("spext.autocomplete.assist.unsupported")}
      </Alert>
    );
  }
  const status = enabled ? state.status : "off";
  const windows = state.platform === "windows";
  return (
    <div className="flex flex-col gap-2">
      {state.experimental && (
        <Alert variant="info" contained>
          {t("spext.autocomplete.assist.experimental")}
        </Alert>
      )}
      <div className="flex items-center gap-2 text-sm">
        <Badge variant={status === "running" ? "primary" : "secondary"}>
          {t(`spext.autocomplete.assist.status.${status}`)}
        </Badge>
        {state.detail && (
          <span className="text-xs text-ink-3">{state.detail}</span>
        )}
      </div>
      {windows && (
        <span className="text-xs text-ink-3">
          {t("spext.autocomplete.assist.windowsElevated")}
        </span>
      )}
      {enabled && !state.permitted && (
        <Alert variant="warning" contained>
          <div className="flex flex-col gap-2">
            <span>{t("spext.autocomplete.assist.permission.missing")}</span>
            <div>
              <Button
                variant="secondary"
                size="sm"
                onClick={() =>
                  void commands.openAutocompletePermissionSettings()
                }
              >
                {t("spext.autocomplete.assist.permission.open")}
              </Button>
            </div>
          </div>
        </Alert>
      )}
    </div>
  );
};

const Row: React.FC<{ label: string; value: React.ReactNode }> = ({
  label,
  value,
}) => (
  <div className="flex gap-3 text-xs">
    <span className="w-28 shrink-0 text-ink-3">{label}</span>
    <span className="min-w-0 break-all">{value}</span>
  </div>
);

const DiagnosticsPanel: React.FC<{ windows: boolean }> = ({ windows }) => {
  const { t } = useTranslation();
  const [on, setOn] = useState(false);
  const [diag, setDiag] = useState<Diagnostics | null>(null);

  useEffect(() => {
    void commands.setAutocompleteDiagnostics(on);
    if (!on) {
      setDiag(null);
      return;
    }
    const id = window.setInterval(() => {
      void commands
        .getAutocompleteDiagnostics()
        .then((j) => setDiag(parseDiagnostics(j)));
    }, 500);
    return () => window.clearInterval(id);
  }, [on]);

  // 离开这一页就关掉（诊断里有正在打的字，只在看的时候留在内存里）
  useEffect(() => () => void commands.setAutocompleteDiagnostics(false), []);

  const ms = (v: number | null | undefined) =>
    v == null ? "—" : `${Math.round(v)} ms`;
  const yes = (v: boolean) =>
    v ? t("spext.autocomplete.diag.yes") : t("spext.autocomplete.diag.no");
  const outcome = (code: string) =>
    t(`spext.autocomplete.diag.outcomes.${code}`, {
      defaultValue: t(`spext.autocomplete.reasons.${code}`, {
        defaultValue: code,
      }),
    });

  return (
    <SettingContainer
      title={t("spext.autocomplete.diag.title")}
      description={t("spext.autocomplete.diag.description")}
      descriptionMode="inline"
      layout="stacked"
      grouped={true}
    >
      <div className="flex flex-col gap-2">
        <div>
          <Button variant="secondary" size="sm" onClick={() => setOn(!on)}>
            {on
              ? t("spext.autocomplete.diag.stop")
              : t("spext.autocomplete.diag.start")}
          </Button>
        </div>
        {on && !diag && (
          <div className="text-xs text-ink-3">
            {t("spext.autocomplete.diag.waiting")}
          </div>
        )}
        {on && diag && (
          <div className="flex flex-col gap-1 rounded-lg border border-line px-3 py-2">
            <Row
              label={t("spext.autocomplete.diag.app")}
              value={`${diag.app_name || "—"} (${diag.app_id || "—"}) · ${diag.role || "—"}`}
            />
            <Row
              label={t("spext.autocomplete.diag.before")}
              value={
                <>
                  <span className="text-ink-3">
                    {t("spext.autocomplete.diag.chars", {
                      n: String(diag.before_chars),
                    })}
                  </span>{" "}
                  …{diag.before_tail}
                  {diag.after_has_text && (
                    <span className="text-ink-3">
                      {" "}
                      {t("spext.autocomplete.diag.afterText")}
                    </span>
                  )}
                </>
              }
            />
            <Row
              label={t("spext.autocomplete.diag.caret")}
              value={
                diag.caret
                  ? `x ${Math.round(diag.caret[0])}, y ${Math.round(diag.caret[1])}, h ${Math.round(diag.caret[2])} · ${t(`spext.autocomplete.diag.caretSources.${diag.caret_source ?? "none"}`)}${diag.font_size ? ` · ${diag.font_size.toFixed(1)} ${windows ? "px" : "pt"}` : ""}`
                  : t("spext.autocomplete.diag.caretSources.none")
              }
            />
            <Row
              label={t("spext.autocomplete.diag.ime")}
              value={`${diag.input_source || "—"} · ${t("spext.autocomplete.diag.composing")} ${yes(diag.composing)} (${diag.composing_signal})`}
            />
            <Row
              label={t("spext.autocomplete.diag.secure")}
              value={yes(diag.secure_input)}
            />
            <Row
              label={t("spext.autocomplete.diag.outcome")}
              value={outcome(diag.outcome)}
            />
            <Row
              label={t("spext.autocomplete.diag.suggestion")}
              value={
                diag.suggestion
                  ? `${diag.suggestion} · ${diag.confidence?.toFixed(2) ?? "—"}`
                  : "—"
              }
            />
            <Row
              label={t("spext.autocomplete.diag.timings")}
              value={t("spext.autocomplete.diag.timingsValue", {
                wait: ms(diag.wait_ms),
                read: ms(diag.read_ms),
                request: ms(diag.request_ms),
                first: ms(diag.first_piece_ms),
                total: ms(diag.key_to_show_ms),
              })}
            />
            {diag.insert && (
              <Row
                label={t("spext.autocomplete.diag.insert")}
                value={t("spext.autocomplete.diag.insertValue", {
                  method: t(
                    `spext.autocomplete.diag.methods.${diag.insert.method}`,
                  ),
                  verify: t(
                    `spext.autocomplete.diag.verify.${diag.insert.verify.kind}`,
                  ),
                  ms: ms(diag.insert.ms),
                  extra: diag.insert.rolled_back
                    ? t("spext.autocomplete.diag.rolledBack")
                    : (diag.insert.error ?? ""),
                })}
              />
            )}
            {diag.recent.length > 0 && (
              <Row
                label={t("spext.autocomplete.diag.recent")}
                value={diag.recent
                  .map((r) => `${r.app || "—"}: ${outcome(r.outcome)}`)
                  .join("；")}
              />
            )}
          </div>
        )}
      </div>
    </SettingContainer>
  );
};

export const AssistSettings: React.FC<{
  settings: Settings;
  save: (patch: Partial<Settings>) => Promise<void>;
}> = ({ settings: s, save }) => {
  const { t } = useTranslation();
  const { state, refresh } = useAssistState(s.enabled);
  const [apps, setApps] = useState(s.blocked_apps.join("\n"));
  useEffect(() => setApps(s.blocked_apps.join("\n")), [s.blocked_apps]);

  if (!state) return null;
  const windows = state.platform === "windows";
  const keyOptions = (keys: string[]) =>
    keys.map((k) => ({
      value: k,
      label: t(
        `spext.autocomplete.assist.${windows ? "keysWin" : "keys"}.${k}`,
      ),
    }));
  const disabled = !state.supported;

  return (
    <SettingsGroup title={t("spext.autocomplete.assist.group")}>
      <SettingContainer
        title={t("spext.autocomplete.assist.status.title")}
        description={t("spext.autocomplete.assist.status.description")}
        descriptionMode="tooltip"
        layout="stacked"
        grouped={true}
      >
        <StatusRow state={state} enabled={s.enabled} />
      </SettingContainer>
      <SettingContainer
        title={t("spext.autocomplete.assist.accept.label")}
        description={t("spext.autocomplete.assist.accept.description")}
        descriptionMode="tooltip"
        grouped={true}
        disabled={disabled}
      >
        <Dropdown
          options={keyOptions(ACCEPT_KEYS).filter(
            (o) => o.value !== s.word_key,
          )}
          selectedValue={s.accept_key}
          onSelect={(v) => void save({ accept_key: v })}
          disabled={disabled}
        />
      </SettingContainer>
      <SettingContainer
        title={t("spext.autocomplete.assist.word.label")}
        description={t(
          windows
            ? "spext.autocomplete.assist.word.descriptionWin"
            : "spext.autocomplete.assist.word.description",
        )}
        descriptionMode="tooltip"
        grouped={true}
        disabled={disabled}
      >
        <Dropdown
          options={keyOptions(WORD_KEYS).filter(
            (o) => o.value !== s.accept_key,
          )}
          selectedValue={s.word_key}
          onSelect={(v) => void save({ word_key: v })}
          disabled={disabled}
        />
      </SettingContainer>
      <Slider
        value={s.pause_ms}
        onChange={(v) => void save({ pause_ms: v })}
        min={50}
        max={1500}
        step={50}
        label={t("spext.autocomplete.assist.pause.label")}
        description={t("spext.autocomplete.assist.pause.description")}
        descriptionMode="tooltip"
        grouped={true}
        disabled={disabled}
        formatValue={(v) => `${v} ms`}
        onReset={() => void save({ pause_ms: DEFAULT_PAUSE_MS })}
      />
      <ToggleSwitch
        checked={s.dev_apps}
        onChange={(v) => void save({ dev_apps: v })}
        label={t("spext.autocomplete.assist.devApps.label")}
        description={t("spext.autocomplete.assist.devApps.description")}
        descriptionMode="tooltip"
        grouped={true}
        disabled={disabled}
      />
      <SettingContainer
        title={t("spext.autocomplete.assist.blocked.label")}
        description={t(
          windows
            ? "spext.autocomplete.assist.blocked.descriptionWin"
            : "spext.autocomplete.assist.blocked.description",
        )}
        descriptionMode="inline"
        layout="stacked"
        grouped={true}
        disabled={disabled}
      >
        <Textarea
          variant="compact"
          value={apps}
          placeholder={t(
            windows
              ? "spext.autocomplete.assist.blocked.placeholderWin"
              : "spext.autocomplete.assist.blocked.placeholder",
          )}
          onChange={(e) => setApps(e.target.value)}
          onBlur={() =>
            void save({
              blocked_apps: apps
                .split(/[\n,]/)
                .map((a) => a.trim())
                .filter(Boolean),
            })
          }
          disabled={disabled}
        />
      </SettingContainer>
      <ToggleSwitch
        checked={s.record_accepted}
        onChange={(v) => void save({ record_accepted: v })}
        label={t("spext.autocomplete.assist.record.label")}
        description={t("spext.autocomplete.assist.record.description")}
        descriptionMode="tooltip"
        grouped={true}
      />
      <SettingContainer
        title={t("spext.autocomplete.assist.recorded.label")}
        description={t("spext.autocomplete.assist.recorded.description")}
        descriptionMode="tooltip"
        grouped={true}
      >
        <div className="flex items-center gap-2">
          <span className="text-sm text-ink-3">
            {t("spext.autocomplete.assist.recorded.count", {
              n: String(state.accepted_count),
            })}
          </span>
          <Button
            variant="danger-ghost"
            size="sm"
            disabled={state.accepted_count === 0}
            onClick={() =>
              void commands.clearAutocompleteAccepted().then(() => refresh())
            }
          >
            {t("spext.autocomplete.assist.recorded.clear")}
          </Button>
        </div>
      </SettingContainer>
      {state.platform === "macos" && (
        <>
          <ToggleSwitch
            checked={s.electron_ax}
            onChange={(v) => void save({ electron_ax: v })}
            label={t("spext.autocomplete.assist.electron.label")}
            description={t("spext.autocomplete.assist.electron.description")}
            descriptionMode="tooltip"
            grouped={true}
            disabled={disabled}
          />
          <ToggleSwitch
            checked={s.chrome_ax}
            onChange={(v) => void save({ chrome_ax: v })}
            label={t("spext.autocomplete.assist.chrome.label")}
            description={t("spext.autocomplete.assist.chrome.description")}
            descriptionMode="tooltip"
            grouped={true}
            disabled={disabled}
          />
        </>
      )}
      {state.supported && <DiagnosticsPanel windows={windows} />}
    </SettingsGroup>
  );
};
