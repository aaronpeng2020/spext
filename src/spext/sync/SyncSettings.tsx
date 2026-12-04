// 设置里的「同步」页（M5 工作包 2）：开始同步、加入（先预览再确认）、状态、添加设备（二维码）、设备列表、
// 撤销、设备丢了（撤销并换密钥）、停止同步、不加密连接的开关、诊断。
// 后端见 src-tauri/src/spext/sync/，纯逻辑在 syncLogic.ts；设计见 docs/m5.md「工作包 2」。
import React, { useCallback, useEffect, useReducer, useState } from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { RefreshCw } from "lucide-react";
import {
  commands,
  type DeviceItem,
  type DiagnosticsView,
  type PairingView,
  type RotationView,
  type SyncErrorView,
  type SyncView,
} from "@/bindings";
import { Button } from "@/components/ui/Button";
import { Input } from "@/components/ui/Input";
import { Textarea } from "@/components/ui/Textarea";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Switch } from "@/components/ui/Switch";
import { useModesStore } from "@/spext/modes/modesStore";
import { useSettingsStore } from "@/stores/settingsStore";
import {
  canConfirmJoin,
  clockSkewWarning,
  errorKey,
  fixKey,
  isEnabled,
  JOIN_START,
  joinReducer,
  oldSpaceWarning,
  pastedKind,
  previewWarnings,
  serverAddressProblem,
  SETUP_DOC_URL,
  statusLine,
  SYNC_CHANGED_EVENT,
  SYNC_STATUS_EVENT,
  syncChangedSettings,
} from "./syncLogic";

export const SyncSidebarIcon = RefreshCw;

// 别的设备改了模式或提示词：刷新模式页和设置（不管同步页开没开）
void listen<string[]>(SYNC_CHANGED_EVENT, (e) => {
  if (syncChangedSettings(e.payload)) {
    void useModesStore.getState().load();
    void useSettingsStore.getState().refreshSettings();
  }
});

const ErrorText: React.FC<{ error: SyncErrorView | null }> = ({ error }) => {
  const { t } = useTranslation();
  if (!error) return null;
  const fix = fixKey(error.code);
  return (
    <div className="text-xs text-red-500 space-y-0.5" role="alert">
      <p>{t(errorKey(error.code))}</p>
      {fix && <p className="text-ink-2">{t(fix)}</p>}
    </div>
  );
};

const Row: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <div className="px-4 py-3 space-y-2">{children}</div>
);

const Label: React.FC<{ children: React.ReactNode; htmlFor?: string }> = ({
  children,
  htmlFor,
}) => (
  <label htmlFor={htmlFor} className="block text-xs text-ink-2">
    {children}
  </label>
);

const formatTime = (ms: number, lang: string) =>
  new Date(ms).toLocaleString(lang);

/** 配对信息：默认遮住，点一下才显示（拿到它的人能读写全部数据）。 */
const PairingBox: React.FC<{ pairing: PairingView }> = ({ pairing }) => {
  const { t } = useTranslation();
  const [shown, setShown] = useState(false);
  const [copied, setCopied] = useState(false);
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(pairing.link);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };
  return (
    <div className="space-y-2">
      <p className="text-xs text-amber-600 dark:text-amber-400 font-medium">
        {t("spext.sync.pairing.warning")}
      </p>
      {shown ? (
        <div className="flex flex-col items-start gap-2">
          <img
            alt={t("spext.sync.pairing.qrAlt")}
            className="w-48 h-48 bg-white rounded"
            src={`data:image/svg+xml;utf8,${encodeURIComponent(pairing.qr_svg)}`}
          />
          <p className="text-xs text-ink-2">{t("spext.sync.pairing.scan")}</p>
          <code className="text-xs break-all select-all bg-wash rounded p-2 w-full">
            {pairing.link}
          </code>
          <p className="text-xs text-ink-3">
            {t("spext.sync.pairing.codeHint", { server: pairing.server })}
          </p>
          <code className="text-xs break-all select-all bg-wash rounded p-2 w-full">
            {pairing.code}
          </code>
          <div className="flex gap-2">
            <Button size="sm" variant="secondary" onClick={copy}>
              {copied
                ? t("spext.sync.pairing.copied")
                : t("spext.sync.pairing.copy")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setShown(false)}>
              {t("spext.sync.pairing.hide")}
            </Button>
          </div>
        </div>
      ) : (
        <Button size="sm" variant="secondary" onClick={() => setShown(true)}>
          {t("spext.sync.pairing.show")}
        </Button>
      )}
    </div>
  );
};

// ---------------------------------------------------------------------------
// 没开同步
// ---------------------------------------------------------------------------

const StartForm: React.FC<{
  view: SyncView;
  defaultName: string;
  onDone: (v: SyncView) => void;
}> = ({ view, defaultName, onDone }) => {
  const { t } = useTranslation();
  const [server, setServer] = useState(view.server);
  const [invite, setInvite] = useState("");
  const [name, setName] = useState(view.device_name);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<SyncErrorView | null>(null);
  const problem = serverAddressProblem(server, view.allow_insecure_http);
  const start = async () => {
    setBusy(true);
    setError(null);
    const r = await commands.syncStart(
      server.trim(),
      invite.trim() || null,
      name,
    );
    setBusy(false);
    if (r.status === "ok") onDone(r.data);
    else setError(r.error);
  };
  return (
    <Row>
      <h3 className="text-sm font-medium">{t("spext.sync.start.title")}</h3>
      <p className="text-xs text-ink-3">{t("spext.sync.start.description")}</p>
      <Label htmlFor="sync-server">{t("spext.sync.start.server")}</Label>
      <Input
        id="sync-server"
        className="w-full"
        value={server}
        placeholder="https://sync.example.com"
        onChange={(e) => setServer(e.target.value)}
      />
      {server.trim() !== "" && problem && (
        <p className="text-xs text-red-500">
          {t(`spext.sync.address.${problem}`)}
        </p>
      )}
      <Label htmlFor="sync-invite">{t("spext.sync.start.invite")}</Label>
      <Input
        id="sync-invite"
        className="w-full"
        value={invite}
        onChange={(e) => setInvite(e.target.value)}
      />
      <Label htmlFor="sync-name">{t("spext.sync.deviceName")}</Label>
      <Input
        id="sync-name"
        className="w-full"
        value={name}
        placeholder={defaultName}
        onChange={(e) => setName(e.target.value)}
      />
      <ErrorText error={error} />
      <Button size="sm" disabled={busy || problem !== null} onClick={start}>
        {busy ? t("spext.sync.start.busy") : t("spext.sync.start.button")}
      </Button>
    </Row>
  );
};

const JoinForm: React.FC<{
  view: SyncView;
  defaultName: string;
  onDone: (v: SyncView) => void;
}> = ({ view, defaultName, onDone }) => {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const [server, setServer] = useState(view.server);
  const [name, setName] = useState(view.device_name);
  const [state, dispatch] = useReducer(joinReducer, JOIN_START);
  const kind = pastedKind(text);

  const preview = async () => {
    dispatch({ type: "submit" });
    const r = await commands.syncPreviewJoin(
      text.trim(),
      kind === "code" ? server.trim() || null : null,
      name,
    );
    if (r.status === "ok") dispatch({ type: "previewed", preview: r.data });
    else dispatch({ type: "failed", error: r.error });
  };
  const confirm = async () => {
    if (state.step !== "preview") return;
    const upload = state.uploadExisting;
    dispatch({ type: "confirm" });
    const r = await commands.syncConfirmJoin(upload);
    if (r.status === "ok") {
      dispatch({ type: "joined" });
      onDone(r.data);
    } else dispatch({ type: "failed", error: r.error });
  };
  const cancel = async () => {
    dispatch({ type: "cancel" });
    await commands.syncCancelJoin();
  };

  return (
    <Row>
      <h3 className="text-sm font-medium">{t("spext.sync.join.title")}</h3>
      <p className="text-xs text-ink-3">{t("spext.sync.join.description")}</p>
      {(state.step === "input" ||
        state.step === "previewing" ||
        state.step === "error") && (
        <>
          <Label htmlFor="sync-paste">{t("spext.sync.join.paste")}</Label>
          <Textarea
            id="sync-paste"
            className="w-full font-mono text-xs"
            rows={3}
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
          {kind === "code" && (
            <>
              <Label htmlFor="sync-join-server">
                {t("spext.sync.start.server")}
              </Label>
              <Input
                id="sync-join-server"
                className="w-full"
                value={server}
                placeholder="https://sync.example.com"
                onChange={(e) => setServer(e.target.value)}
              />
            </>
          )}
          <Label htmlFor="sync-join-name">{t("spext.sync.deviceName")}</Label>
          <Input
            id="sync-join-name"
            className="w-full"
            value={name}
            placeholder={defaultName}
            onChange={(e) => setName(e.target.value)}
          />
          {state.step === "error" && <ErrorText error={state.error} />}
          <Button
            size="sm"
            disabled={kind === "unknown" || state.step === "previewing"}
            onClick={() => {
              if (state.step === "error") dispatch({ type: "back" });
              void preview();
            }}
          >
            {state.step === "previewing"
              ? t("spext.sync.join.previewing")
              : t("spext.sync.join.previewButton")}
          </Button>
        </>
      )}
      {(state.step === "preview" || state.step === "joining") && (
        <div className="space-y-2 border border-line rounded-md p-3">
          <p className="text-sm">
            {t("spext.sync.join.server")}{" "}
            <span className="font-semibold">{state.preview.host}</span>{" "}
            <span
              className={
                state.preview.secure ? "text-green-600" : "text-amber-600"
              }
            >
              {state.preview.secure
                ? t("spext.sync.join.https")
                : t("spext.sync.join.http")}
            </span>
          </p>
          <p className="text-xs text-ink-3 break-all">{state.preview.server}</p>
          <p className="text-sm">
            {t("spext.sync.join.localRecords", {
              count: state.preview.local_records,
            })}
          </p>
          {previewWarnings(state.preview).map((k) => (
            <p key={k} className="text-xs text-amber-600 dark:text-amber-400">
              {t(k)}
            </p>
          ))}
          <p className="text-xs text-ink-2">{t("spext.sync.join.trust")}</p>
          {state.step === "preview" && (
            <label className="flex items-center gap-2 text-sm">
              <Switch
                checked={!state.uploadExisting}
                ariaLabel={t("spext.sync.join.skipUpload")}
                onChange={(skip) =>
                  dispatch({ type: "toggleUpload", uploadExisting: !skip })
                }
              />
              <span>{t("spext.sync.join.skipUpload")}</span>
            </label>
          )}
          <div className="flex gap-2">
            <Button
              size="sm"
              disabled={!canConfirmJoin(state)}
              onClick={confirm}
            >
              {state.step === "joining"
                ? t("spext.sync.join.joining")
                : t("spext.sync.join.confirm")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              disabled={state.step === "joining"}
              onClick={cancel}
            >
              {t("spext.sync.cancel")}
            </Button>
          </div>
        </div>
      )}
    </Row>
  );
};

const SyncOff: React.FC<{
  view: SyncView;
  onView: (v: SyncView) => void;
}> = ({ view, onView }) => {
  const { t } = useTranslation();
  const [defaultName, setDefaultName] = useState("");
  useEffect(() => {
    void commands.syncDefaultDeviceName().then(setDefaultName);
  }, []);
  return (
    <>
      <SettingsGroup title={t("spext.sync.title")}>
        <Row>
          <p className="text-sm">{t("spext.sync.intro")}</p>
          <ul className="text-xs text-ink-2 list-disc ps-4 space-y-1">
            <li>{t("spext.sync.introE2e")}</li>
            <li>{t("spext.sync.introServer")}</li>
            <li>{t("spext.sync.introWhat")}</li>
          </ul>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void openUrl(SETUP_DOC_URL)}
          >
            {t("spext.sync.setupDoc")}
          </Button>
        </Row>
      </SettingsGroup>
      <SettingsGroup>
        <StartForm view={view} defaultName={defaultName} onDone={onView} />
      </SettingsGroup>
      <SettingsGroup>
        <JoinForm view={view} defaultName={defaultName} onDone={onView} />
      </SettingsGroup>
    </>
  );
};

// ---------------------------------------------------------------------------
// 开着同步
// ---------------------------------------------------------------------------

const StatusBox: React.FC<{
  view: SyncView;
  onView: (v: SyncView) => void;
}> = ({ view, onView }) => {
  const { t, i18n } = useTranslation();
  const [busy, setBusy] = useState(false);
  const [code, setCode] = useState("");
  const [error, setError] = useState<SyncErrorView | null>(null);
  const line = statusLine(view);
  const run = async (
    f: () => Promise<
      | { status: "ok"; data: SyncView }
      | { status: "error"; error: SyncErrorView }
    >,
  ) => {
    setBusy(true);
    setError(null);
    const r = await f();
    setBusy(false);
    if (r.status === "ok") onView(r.data);
    else setError(r.error);
  };
  const toneClass = {
    ok: "text-green-600",
    busy: "text-ink-2",
    warn: "text-amber-600",
    error: "text-red-500",
    off: "text-ink-3",
  }[line.tone];
  return (
    <Row>
      <p className={`text-sm font-medium ${toneClass}`}>
        {"at" in line
          ? t(line.key, { time: formatTime(line.at, i18n.language) })
          : t(line.key)}
      </p>
      {view.progress && (
        <p className="text-xs text-ink-3">
          {t(`spext.sync.progress.${view.progress.phase}`, {
            done: view.progress.done,
            total: view.progress.total,
          })}
        </p>
      )}
      <p className="text-xs text-ink-3">
        {t("spext.sync.server", { host: view.host || view.server })}
        {" · "}
        {t("spext.sync.pending", { count: view.pending_push })}
      </p>
      {view.error && <ErrorText error={view.error} />}
      {clockSkewWarning(view) && (
        <p className="text-xs text-amber-600">
          {t("spext.sync.clockSkew", {
            minutes: Math.round(Math.abs(view.clock_skew_ms) / 60000),
          })}
        </p>
      )}
      {oldSpaceWarning(view) && (
        <p className="text-xs text-red-500">{t("spext.sync.oldSpaceOpen")}</p>
      )}
      {view.state === "key_unavailable" ? (
        <div className="space-y-2">
          <p className="text-xs text-ink-2">{t("spext.sync.key.explain")}</p>
          <Button
            size="sm"
            disabled={busy}
            onClick={() => run(commands.syncRetryKey)}
          >
            {t("spext.sync.key.retry")}
          </Button>
          <Label htmlFor="sync-restore">{t("spext.sync.key.restore")}</Label>
          <Input
            id="sync-restore"
            className="w-full font-mono"
            value={code}
            onChange={(e) => setCode(e.target.value)}
          />
          <Button
            size="sm"
            variant="secondary"
            disabled={busy || !code.trim()}
            onClick={() => run(() => commands.syncRestoreKey(code.trim()))}
          >
            {t("spext.sync.key.restoreButton")}
          </Button>
        </div>
      ) : (
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            disabled={busy || view.state === "syncing"}
            onClick={() => run(commands.syncNow)}
          >
            {t("spext.sync.syncNow")}
          </Button>
          {view.upload_pending && (
            <Button
              size="sm"
              variant="secondary"
              disabled={busy}
              onClick={() => run(commands.syncUploadExisting)}
            >
              {t("spext.sync.uploadExisting")}
            </Button>
          )}
        </div>
      )}
      <ErrorText error={error} />
    </Row>
  );
};

const AddDevice: React.FC = () => {
  const { t } = useTranslation();
  const [pairing, setPairing] = useState<PairingView | null>(null);
  const [error, setError] = useState<SyncErrorView | null>(null);
  const load = async () => {
    const r = await commands.syncPairing();
    if (r.status === "ok") setPairing(r.data);
    else setError(r.error);
  };
  return (
    <Row>
      <h3 className="text-sm font-medium">{t("spext.sync.addDevice.title")}</h3>
      <p className="text-xs text-ink-3">
        {t("spext.sync.addDevice.description")}
      </p>
      {pairing ? (
        <PairingBox pairing={pairing} />
      ) : (
        <Button size="sm" variant="secondary" onClick={load}>
          {t("spext.sync.addDevice.button")}
        </Button>
      )}
      <ErrorText error={error} />
    </Row>
  );
};

const deviceName = (d: DeviceItem, t: TFunction) =>
  d.verified ? d.name || d.id.slice(0, 8) : t("spext.sync.devices.unverified");

const Devices: React.FC<{ onRotated: (r: RotationView) => void }> = ({
  onRotated,
}) => {
  const { t, i18n } = useTranslation();
  const [devices, setDevices] = useState<DeviceItem[] | null>(null);
  const [error, setError] = useState<SyncErrorView | null>(null);
  const [confirming, setConfirming] = useState<{
    id: string;
    kind: "revoke" | "lost";
  } | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(async () => {
    const r = await commands.syncDevices();
    if (r.status === "ok") {
      setDevices(r.data);
      setError(null);
    } else setError(r.error);
  }, []);
  useEffect(() => {
    void load();
  }, [load]);
  const act = async () => {
    if (!confirming) return;
    setBusy(true);
    setError(null);
    if (confirming.kind === "revoke") {
      const r = await commands.syncRevoke(confirming.id);
      if (r.status === "error") setError(r.error);
    } else {
      const r = await commands.syncLostDevice(confirming.id);
      if (r.status === "ok") onRotated(r.data);
      else setError(r.error);
    }
    setBusy(false);
    setConfirming(null);
    void load();
  };
  return (
    <Row>
      <div className="flex items-center justify-between">
        <h3 className="text-sm font-medium">{t("spext.sync.devices.title")}</h3>
        <Button size="sm" variant="ghost" onClick={() => void load()}>
          {t("spext.sync.devices.refresh")}
        </Button>
      </div>
      {devices?.map((d) => (
        <div key={d.id} className="border-t border-line pt-2 space-y-1">
          <div className="flex items-center gap-2 text-sm">
            <span className={d.verified ? "" : "text-amber-600"}>
              {deviceName(d, t)}
            </span>
            {d.platform && (
              <span className="text-xs text-ink-3">{d.platform}</span>
            )}
            {d.this_device && (
              <span className="text-xs text-green-600">
                {t("spext.sync.devices.thisDevice")}
              </span>
            )}
            {d.revoked && (
              <span className="text-xs text-red-500">
                {t("spext.sync.devices.revoked")}
              </span>
            )}
          </div>
          {!d.verified && (
            <p className="text-xs text-amber-600">
              {t("spext.sync.devices.unverifiedHint")}
            </p>
          )}
          <p className="text-xs text-ink-3">
            {t("spext.sync.devices.lastSeen", {
              time: formatTime(d.last_seen_ms, i18n.language),
            })}
          </p>
          {!d.this_device && !d.revoked && (
            <div className="flex gap-2">
              <Button
                size="sm"
                variant="ghost"
                onClick={() => setConfirming({ id: d.id, kind: "revoke" })}
              >
                {t("spext.sync.devices.revoke")}
              </Button>
              <Button
                size="sm"
                variant="danger-ghost"
                onClick={() => setConfirming({ id: d.id, kind: "lost" })}
              >
                {t("spext.sync.devices.lost")}
              </Button>
            </div>
          )}
          {confirming?.id === d.id && (
            <div className="space-y-2 bg-wash rounded p-2">
              <p className="text-xs">
                {confirming.kind === "revoke"
                  ? t("spext.sync.devices.revokeExplain")
                  : t("spext.sync.devices.lostExplain")}
              </p>
              <div className="flex gap-2">
                <Button
                  size="sm"
                  variant={confirming.kind === "lost" ? "danger" : "primary"}
                  disabled={busy}
                  onClick={act}
                >
                  {confirming.kind === "revoke"
                    ? t("spext.sync.devices.revokeConfirm")
                    : t("spext.sync.devices.lostConfirm")}
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={busy}
                  onClick={() => setConfirming(null)}
                >
                  {t("spext.sync.cancel")}
                </Button>
              </div>
            </div>
          )}
        </div>
      ))}
      <ErrorText error={error} />
    </Row>
  );
};

const RotationResult: React.FC<{ rotation: RotationView }> = ({ rotation }) => {
  const { t } = useTranslation();
  return (
    <Row>
      <h3 className="text-sm font-medium">{t("spext.sync.rotated.title")}</h3>
      <p className="text-xs text-ink-2">{t("spext.sync.rotated.rejoin")}</p>
      {!rotation.old_space_closed && (
        <p className="text-xs text-red-500">{t("spext.sync.oldSpaceOpen")}</p>
      )}
      {rotation.error && <ErrorText error={rotation.error} />}
      <PairingBox pairing={rotation.pairing} />
    </Row>
  );
};

const StopSync: React.FC<{ onView: (v: SyncView) => void }> = ({ onView }) => {
  const { t } = useTranslation();
  const [step, setStep] = useState<"idle" | "confirm" | "wipe">("idle");
  const [wipe, setWipe] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<SyncErrorView | null>(null);
  const stop = async () => {
    setBusy(true);
    setError(null);
    const r = await commands.syncStop(wipe);
    setBusy(false);
    if (r.status === "ok") onView(r.data);
    else setError(r.error);
  };
  return (
    <Row>
      <h3 className="text-sm font-medium">{t("spext.sync.stop.title")}</h3>
      <p className="text-xs text-ink-3">{t("spext.sync.stop.description")}</p>
      {step === "idle" && (
        <Button
          size="sm"
          variant="danger-ghost"
          onClick={() => setStep("confirm")}
        >
          {t("spext.sync.stop.button")}
        </Button>
      )}
      {step !== "idle" && (
        <div className="space-y-2">
          <label className="flex items-center gap-2 text-sm">
            <Switch
              checked={wipe}
              ariaLabel={t("spext.sync.stop.wipe")}
              onChange={(v) => {
                setWipe(v);
                setStep("confirm");
              }}
            />
            <span>{t("spext.sync.stop.wipe")}</span>
          </label>
          {wipe && (
            <p className="text-xs text-red-500">
              {t("spext.sync.stop.wipeWarning")}
            </p>
          )}
          <div className="flex gap-2">
            {wipe && step === "confirm" ? (
              <Button
                size="sm"
                variant="danger"
                disabled={busy}
                onClick={() => setStep("wipe")}
              >
                {t("spext.sync.stop.wipeButton")}
              </Button>
            ) : (
              <Button size="sm" variant="danger" disabled={busy} onClick={stop}>
                {wipe
                  ? t("spext.sync.stop.wipeConfirm")
                  : t("spext.sync.stop.confirm")}
              </Button>
            )}
            <Button
              size="sm"
              variant="secondary"
              disabled={busy}
              onClick={() => {
                setStep("idle");
                setWipe(false);
              }}
            >
              {t("spext.sync.cancel")}
            </Button>
          </div>
        </div>
      )}
      <ErrorText error={error} />
    </Row>
  );
};

const Diagnostics: React.FC<{ view: SyncView }> = ({ view }) => {
  const { t, i18n } = useTranslation();
  const [open, setOpen] = useState(false);
  const [diag, setDiag] = useState<DiagnosticsView | null>(null);
  useEffect(() => {
    if (!open) return;
    void commands.syncDiagnostics().then((r) => {
      if (r.status === "ok") setDiag(r.data);
    });
  }, [open, view.last_sync_ms]);
  const report = view.last_report;
  return (
    <Row>
      <button
        type="button"
        className="text-sm font-medium cursor-pointer"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {open ? "▾ " : "▸ "}
        {t("spext.sync.diagnostics.title")}
      </button>
      {open && (
        <div className="text-xs text-ink-2 space-y-2">
          {report && (
            <p>
              {t("spext.sync.diagnostics.lastReport", {
                pulled: report.pulled,
                applied: report.applied,
                pushed: report.pushed,
                failed: report.failed,
                quarantined: report.quarantined,
                deferred: report.deferred,
                rejected: report.rejected,
                tooLarge: report.too_large,
              })}
            </p>
          )}
          {diag && (
            <>
              <table className="w-full text-start">
                <thead>
                  <tr className="text-ink-3">
                    <th className="text-start font-normal">
                      {t("spext.sync.diagnostics.collection")}
                    </th>
                    <th className="text-end font-normal">
                      {t("spext.sync.diagnostics.synced")}
                    </th>
                    <th className="text-end font-normal">
                      {t("spext.sync.diagnostics.deleted")}
                    </th>
                    <th className="text-end font-normal">
                      {t("spext.sync.diagnostics.forgotten")}
                    </th>
                    <th className="text-end font-normal">
                      {t("spext.sync.diagnostics.pendingPush")}
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {diag.collections.map((c) => (
                    <tr key={c.coll}>
                      <td>{t(`spext.sync.collections.${c.coll}`, c.coll)}</td>
                      <td className="text-end">{c.synced}</td>
                      <td className="text-end">{c.deleted}</td>
                      <td className="text-end">{c.forgotten}</td>
                      <td className="text-end">{c.pending_push}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <p>
                {t("spext.sync.diagnostics.pending")}{" "}
                {diag.pending.length === 0
                  ? "0"
                  : diag.pending.map(([k, n]) => `${k}: ${n}`).join(", ")}
              </p>
              {diag.recent_errors.length > 0 && (
                <div>
                  <p>{t("spext.sync.diagnostics.recentErrors")}</p>
                  <ul className="list-disc ps-4">
                    {diag.recent_errors.map(([at, code, detail]) => (
                      <li key={`${at}-${code}`}>
                        {formatTime(at, i18n.language)} · {t(errorKey(code))}
                        <span className="text-ink-3"> ({detail})</span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
            </>
          )}
        </div>
      )}
    </Row>
  );
};

const SyncOn: React.FC<{
  view: SyncView;
  onView: (v: SyncView) => void;
}> = ({ view, onView }) => {
  const { t } = useTranslation();
  const [rotation, setRotation] = useState<RotationView | null>(null);
  const usable = view.state !== "key_unavailable";
  return (
    <>
      <SettingsGroup title={t("spext.sync.title")}>
        <StatusBox view={view} onView={onView} />
      </SettingsGroup>
      {rotation && (
        <SettingsGroup>
          <RotationResult rotation={rotation} />
        </SettingsGroup>
      )}
      {usable && (
        <SettingsGroup>
          <AddDevice />
          <Devices onRotated={setRotation} />
        </SettingsGroup>
      )}
      <SettingsGroup>
        <StopSync onView={onView} />
      </SettingsGroup>
      <SettingsGroup>
        <Diagnostics view={view} />
      </SettingsGroup>
    </>
  );
};

const Advanced: React.FC<{
  view: SyncView;
  onView: (v: SyncView) => void;
}> = ({ view, onView }) => {
  const { t } = useTranslation();
  const [open, setOpen] = useState(view.allow_insecure_http);
  return (
    <SettingsGroup>
      <Row>
        <button
          type="button"
          className="text-sm font-medium cursor-pointer"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          {open ? "▾ " : "▸ "}
          {t("spext.sync.advanced.title")}
        </button>
        {open && (
          <div className="space-y-2">
            <label className="flex items-center gap-2 text-sm">
              <Switch
                checked={view.allow_insecure_http}
                ariaLabel={t("spext.sync.advanced.insecure")}
                onChange={async (allow) => {
                  const r = await commands.syncSetAllowInsecure(allow);
                  if (r.status === "ok") onView(r.data);
                }}
              />
              <span>{t("spext.sync.advanced.insecure")}</span>
            </label>
            <p className="text-xs text-amber-600 dark:text-amber-400">
              {t("spext.sync.advanced.insecureWarning")}
            </p>
          </div>
        )}
      </Row>
    </SettingsGroup>
  );
};

export const SyncSettingsPage: React.FC = () => {
  const [view, setView] = useState<SyncView | null>(null);
  useEffect(() => {
    void commands.syncGetState().then(setView);
    const unlisten = listen<SyncView>(SYNC_STATUS_EVENT, (e) =>
      setView(e.payload),
    );
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);
  if (!view) return null;
  return (
    <div className="max-w-3xl w-full mx-auto space-y-6">
      {isEnabled(view) ? (
        <SyncOn view={view} onView={setView} />
      ) : (
        <SyncOff view={view} onView={setView} />
      )}
      <Advanced view={view} onView={setView} />
    </div>
  );
};
