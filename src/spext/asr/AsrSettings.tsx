// 设置里的「线上识别」页：默认识别方式、线上服务商的增删改和测试连接。
// 后端见 src-tauri/src/spext/asr.rs；设计见 docs/m1.md 工作包 6。
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Plus } from "lucide-react";
import {
  commands,
  type AsrAudioFormat,
  type AsrProvider,
  type AsrTestResult,
} from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { Button } from "@/components/ui/Button";
import { Dropdown } from "@/components/ui/Dropdown";
import { Input } from "@/components/ui/Input";
import { SettingContainer } from "@/components/ui/SettingContainer";
import { SettingsGroup } from "@/components/ui/SettingsGroup";
import { Switch } from "@/components/ui/Switch";
import { Textarea } from "@/components/ui/Textarea";
import { GATEWAY_PRESET, useAsrStore } from "./asrStore";
import { errorText, testErrorText } from "./errors";
import { RouteSelect } from "./RouteSelect";
import { useGateway } from "./useGateway";

type Preset = "gateway" | "openai" | "groq" | "custom";

const PRESETS: Record<Preset, Omit<AsrProvider, "id">> = {
  gateway: GATEWAY_PRESET,
  openai: {
    name: "OpenAI",
    base_url: "https://api.openai.com/v1",
    model: "gpt-4o-mini-transcribe",
  },
  groq: {
    name: "Groq",
    base_url: "https://api.groq.com/openai/v1",
    model: "whisper-large-v3-turbo",
  },
  custom: {
    name: "whisper.cpp",
    base_url: "http://127.0.0.1:8080/v1",
    model: "whisper-1",
  },
};

const LANGUAGE_FOLLOW = "follow";
const LANGUAGES = ["zh", "en", "auto"] as const;

interface ProviderCardProps {
  provider: AsrProvider;
  apiKey: string;
}

const ProviderCard: React.FC<ProviderCardProps> = ({ provider, apiKey }) => {
  const { t } = useTranslation();
  const { saveProvider, deleteProvider } = useAsrStore();
  const [draft, setDraft] = useState<AsrProvider>(provider);
  const [key, setKey] = useState(apiKey);
  const [timeoutText, setTimeoutText] = useState(
    String(provider.timeout_secs ?? 10),
  );
  const [confirmDelete, setConfirmDelete] = useState(false);
  const [testing, setTesting] = useState(false);
  const [test, setTest] = useState<
    { ok: true; result: AsrTestResult } | { ok: false; error: string } | null
  >(null);

  useEffect(() => setDraft(provider), [provider]);
  useEffect(() => setKey(apiKey), [apiKey]);
  useEffect(() => {
    if (!confirmDelete) return;
    const timer = setTimeout(() => setConfirmDelete(false), 3000);
    return () => clearTimeout(timer);
  }, [confirmDelete]);

  const withTimeout = (p: AsrProvider): AsrProvider => {
    const n = Number.parseInt(timeoutText, 10);
    return { ...p, timeout_secs: Number.isFinite(n) ? n : p.timeout_secs };
  };
  const dirty =
    JSON.stringify(withTimeout(draft)) !== JSON.stringify(provider) ||
    key !== apiKey;

  const save = async () => {
    const result = await saveProvider(withTimeout(draft), key);
    if (typeof result === "string") {
      notify({ title: errorText(t, result) });
      return;
    }
    setTimeoutText(String(result.timeout_secs ?? 10));
  };

  const runTest = async () => {
    setTesting(true);
    setTest(null);
    const result = await commands.testAsrProvider(withTimeout(draft), key);
    setTesting(false);
    setTest(
      result.status === "ok"
        ? { ok: true, result: result.data }
        : { ok: false, error: result.error },
    );
  };

  const set = (changes: Partial<AsrProvider>) =>
    setDraft((d) => ({ ...d, ...changes }));

  // 自建服务只要地址和密钥，识别的参数由它自己定
  const isGateway = draft.kind === "gateway";
  const languageValue = draft.language ?? LANGUAGE_FOLLOW;
  const languageOptions = [
    {
      value: LANGUAGE_FOLLOW,
      label: t("spext.asr.providers.languageOptions.follow"),
    },
    ...LANGUAGES.map((l) => ({
      value: l,
      label: t(`spext.asr.providers.languageOptions.${l}`),
    })),
  ];
  const formatOptions: { value: AsrAudioFormat; label: string }[] = [
    { value: "flac", label: "FLAC" },
    { value: "wav", label: "WAV" },
  ];

  return (
    <SettingsGroup>
      <SettingContainer
        title={t("spext.asr.providers.name")}
        description={t("spext.asr.providers.nameDescription")}
        grouped
        layout="horizontal"
      >
        <Input
          value={draft.name}
          maxLength={40}
          variant="compact"
          onChange={(e) => set({ name: e.target.value })}
          className="min-w-[240px]"
        />
      </SettingContainer>
      <SettingContainer
        title={t("spext.asr.providers.baseUrl")}
        description={t(
          isGateway
            ? "spext.asr.gateway.baseUrlDescription"
            : "spext.asr.providers.baseUrlDescription",
        )}
        grouped
        layout="horizontal"
      >
        <Input
          value={draft.base_url}
          variant="compact"
          spellCheck={false}
          onChange={(e) => set({ base_url: e.target.value })}
          className="min-w-[320px]"
        />
      </SettingContainer>
      <SettingContainer
        title={t("spext.asr.providers.apiKey")}
        description={t("spext.asr.providers.apiKeyDescription")}
        grouped
        layout="horizontal"
      >
        <Input
          type="password"
          value={key}
          variant="compact"
          onChange={(e) => setKey(e.target.value)}
          className="min-w-[320px]"
        />
      </SettingContainer>
      {!isGateway && (
        <>
          <SettingContainer
            title={t("spext.asr.providers.model")}
            description={t("spext.asr.providers.modelDescription")}
            grouped
            layout="horizontal"
          >
            <Input
              value={draft.model}
              variant="compact"
              spellCheck={false}
              onChange={(e) => set({ model: e.target.value })}
              className="min-w-[240px]"
            />
          </SettingContainer>
          <SettingContainer
            title={t("spext.asr.providers.language")}
            description={t("spext.asr.providers.languageDescription")}
            grouped
            layout="horizontal"
          >
            <Dropdown
              options={languageOptions}
              menuClassName="right-0 w-72 max-w-[calc(100vw-2rem)]"
              selectedValue={languageValue}
              onSelect={(v) =>
                set({ language: v === LANGUAGE_FOLLOW ? null : v })
              }
            />
          </SettingContainer>
          <SettingContainer
            title={t("spext.asr.providers.prompt")}
            description={t("spext.asr.providers.promptDescription")}
            grouped
            layout="stacked"
          >
            <Textarea
              value={draft.prompt ?? ""}
              variant="compact"
              onChange={(e) => set({ prompt: e.target.value })}
              className="w-full"
            />
          </SettingContainer>
          <SettingContainer
            title={t("spext.asr.providers.customWords")}
            description={t("spext.asr.providers.customWordsDescription")}
            grouped
            layout="horizontal"
          >
            <Switch
              checked={draft.send_custom_words ?? true}
              onChange={(checked) => set({ send_custom_words: checked })}
              ariaLabel={t("spext.asr.providers.customWords")}
            />
          </SettingContainer>
          <SettingContainer
            title={t("spext.asr.providers.format")}
            description={t("spext.asr.providers.formatDescription")}
            grouped
            layout="horizontal"
          >
            <Dropdown
              options={formatOptions}
              selectedValue={draft.audio_format ?? "flac"}
              onSelect={(v) => set({ audio_format: v as AsrAudioFormat })}
            />
          </SettingContainer>
        </>
      )}
      <SettingContainer
        title={t("spext.asr.providers.timeout")}
        description={t("spext.asr.providers.timeoutDescription")}
        grouped
        layout="horizontal"
      >
        <Input
          type="number"
          min={2}
          max={120}
          value={timeoutText}
          variant="compact"
          onChange={(e) => setTimeoutText(e.target.value)}
          className="w-24"
        />
      </SettingContainer>
      <div className="flex flex-wrap items-center gap-2 px-4 py-3">
        <Button
          variant="primary"
          size="sm"
          onClick={() => void save()}
          disabled={!dirty}
        >
          {dirty
            ? t("spext.asr.providers.save")
            : t("spext.asr.providers.saved")}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          onClick={() => void runTest()}
          disabled={testing}
          title={t("spext.asr.providers.testHint")}
        >
          {testing
            ? t("spext.asr.providers.testing")
            : t("spext.asr.providers.test")}
        </Button>
        <div className="flex-1" />
        {confirmDelete ? (
          <Button
            variant="danger"
            size="sm"
            onClick={async () => {
              const error = await deleteProvider(provider.id);
              if (error) notify({ title: errorText(t, error) });
            }}
          >
            {t("spext.asr.providers.confirmDelete")}
          </Button>
        ) : (
          <Button
            variant="danger-ghost"
            size="sm"
            onClick={() => setConfirmDelete(true)}
          >
            {t("spext.asr.providers.delete")}
          </Button>
        )}
      </div>
      {test && (
        <div
          className={`px-4 pb-3 text-xs ${test.ok ? "text-ink-3" : "text-error"}`}
        >
          {test.ok
            ? t("spext.asr.providers.testOk", { ms: test.result.latency_ms })
            : t("spext.asr.providers.testFailed", {
                reason: testErrorText(t, test.error),
              })}
        </div>
      )}
    </SettingsGroup>
  );
};

export const AsrSettingsPage: React.FC = () => {
  const { t } = useTranslation();
  const { settings, load, saveProvider, setDefaultRoute } = useAsrStore();
  const gateway = useGateway();
  const [adding, setAdding] = useState(false);

  useEffect(() => {
    void load();
  }, [load]);

  const add = async (preset: Preset) => {
    setAdding(true);
    const provider = { id: "", ...PRESETS[preset] };
    if (preset === "gateway") provider.name = t("spext.asr.gateway.name");
    const result = await saveProvider(provider, null);
    setAdding(false);
    if (typeof result === "string") notify({ title: errorText(t, result) });
  };

  const providers = settings?.providers ?? [];
  const presetOptions = (Object.keys(PRESETS) as Preset[]).map((p) => ({
    value: p,
    label: t(`spext.asr.providers.presets.${p}`),
  }));

  return (
    <div className="max-w-3xl w-full mx-auto space-y-4">
      <div className="px-4">
        <h2 className="text-xs font-medium text-ink-3 uppercase tracking-wide">
          {t("spext.asr.title")}
        </h2>
        <p className="text-xs text-ink-3 mt-1">{t("spext.asr.description")}</p>
      </div>
      <SettingsGroup>
        <SettingContainer
          title={t("spext.asr.route.title")}
          description={
            gateway
              ? t("spext.asr.gateway.active", { name: gateway.name })
              : t("spext.asr.route.description")
          }
          grouped
          layout="horizontal"
        >
          <RouteSelect
            value={settings?.default_route ?? "local"}
            onChange={async (route) => {
              const error = await setDefaultRoute(route ?? "local");
              if (error) notify({ title: errorText(t, error) });
            }}
          />
        </SettingContainer>
      </SettingsGroup>
      <div className="px-4">
        <h2 className="text-xs font-medium text-ink-3 uppercase tracking-wide">
          {t("spext.asr.providers.title")}
        </h2>
        <p className="text-xs text-ink-3 mt-1">
          {t("spext.asr.providers.description")}
        </p>
      </div>
      {settings && providers.length === 0 && (
        <p className="px-4 text-sm text-ink-3">
          {t("spext.asr.providers.empty")}
        </p>
      )}
      {providers.map((p) => (
        <ProviderCard
          key={p.id}
          provider={p}
          apiKey={settings?.api_keys?.[p.id] ?? ""}
        />
      ))}
      <div className="px-4 flex items-center gap-2">
        <Plus width={16} height={16} className="text-ink-3" />
        <Dropdown
          options={presetOptions}
          selectedValue={null}
          placeholder={t("spext.asr.providers.add")}
          onSelect={(v) => void add(v as Preset)}
          disabled={adding || !settings}
        />
      </div>
    </div>
  );
};

export { Cloud as AsrSidebarIcon } from "lucide-react";
