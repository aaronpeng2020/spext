// SPEXT 前端逻辑的断言脚本（仓库没有 JS 测试框架，同 keyboard.test.ts）：bun run test:spext
import assert from "node:assert/strict";
import { CURATED_ASR, picksFor } from "@/lib/models/catalog";
import { brandTranslation } from "./branding";
import { spextLanguageIntent, spextSuggestedLanguages } from "./languages";
import { QWEN3_ASR_LARGE, QWEN3_ASR_SMALL, spextPicks } from "./models";
import enOverrides from "./locales/overrides/en.json";
import zhOverrides from "./locales/overrides/zh.json";
import spextEn from "./locales/en.json";
import spextZh from "./locales/zh.json";
import { activeGateway, onlineRoute } from "./asr/asrStore";
import { usesOwnPrompt } from "./modes/ownPrompt";
import { spextShortcutError } from "./modes/shortcutErrors";
import {
  canConfirmJoin,
  clockSkewWarning,
  ERROR_CODES,
  errorKey,
  FIX_CODES,
  fixKey,
  isEnabled,
  JOIN_START,
  joinReducer,
  type JoinState,
  noAudioKey,
  oldSpaceWarning,
  pastedKind,
  previewWarnings,
  serverAddressProblem,
  statusLine,
  syncChangedHistory,
  syncChangedSettings,
} from "./sync/syncLogic";
import type { AsrProvider, JoinPreviewView, Mode, SyncView } from "@/bindings";
import type { TFunction } from "i18next";
import en from "@/i18n/locales/en/translation.json";
import zh from "@/i18n/locales/zh/translation.json";

const all = () => true;
const roles = (langs: string[], tier: "accelerated" | "cpu") =>
  spextPicks(picksFor(langs, all), langs, tier, CURATED_ASR).map(
    (p) => `${p.model.id}:${p.role}`,
  );

// 说中文：有 GPU 推荐 1.7B，没有 GPU 推荐 0.6B
for (const langs of [["zh"], ["zh", "en"], ["en", "zh"]]) {
  const gpu = roles(langs, "accelerated");
  assert.equal(gpu[0], `${QWEN3_ASR_LARGE}:pick`);
  assert.ok(gpu.includes(`${QWEN3_ASR_SMALL}:faster`));
  const cpu = roles(langs, "cpu");
  assert.equal(cpu[0], `${QWEN3_ASR_SMALL}:pick`);
  assert.equal(cpu.filter((r) => r.endsWith(":pick")).length, 1);
  assert.ok(
    !cpu.some(
      (r) => r.startsWith(`${QWEN3_ASR_SMALL}:`) && !r.endsWith(":pick"),
    ),
  );
}
// 不说中文：和上游一样
for (const langs of [["en"], ["ja", "en"], ["yue", "en"]]) {
  for (const tier of ["accelerated", "cpu"] as const) {
    assert.deepEqual(
      spextPicks(picksFor(langs, all), langs, tier, CURATED_ASR),
      picksFor(langs, all),
    );
  }
}
// 应用里没有 Qwen3-ASR 可下载时不改
const noQwen = CURATED_ASR.filter((m) => !m.id.startsWith("Qwen3-ASR"));
assert.deepEqual(
  spextPicks(picksFor(["zh"], all), ["zh"], "accelerated", noQwen),
  picksFor(["zh"], all),
);

// 引导第一屏的默认语言：总有普通话
assert.deepEqual(spextSuggestedLanguages(["en"]), ["zh", "en"]);
assert.deepEqual(spextSuggestedLanguages(["zh", "en"]), ["zh", "en"]);
assert.deepEqual(spextSuggestedLanguages(["yue", "en"]), ["yue", "en"]);
assert.deepEqual(spextSuggestedLanguages(["de", "en"]), ["zh", "de", "en"]);

// 识别语言：只说中英时强制中文，否则自动
assert.equal(spextLanguageIntent(["zh", "en"]), "zh");
assert.equal(spextLanguageIntent(["zh"]), "zh");
assert.equal(spextLanguageIntent(["en"]), "auto");
assert.equal(spextLanguageIntent(["zh", "ja"]), "auto");
assert.equal(spextLanguageIntent(["yue", "en"]), "auto");

// 译文修正：覆盖生效、其他键不丢、产品名照样换
const branded = brandTranslation("zh", zh) as typeof zh;
assert.equal(
  branded.settings.advanced.autostart.label,
  zhOverrides.settings.advanced.autostart.label,
);
assert.match(branded.settings.about.acknowledgments.ggml.details, /^SPEXT /);
assert.equal(
  branded.settings.advanced.autostart.description,
  zh.settings.advanced.autostart.description.replace(/\bHandy\b/g, "SPEXT"),
);
const count = (o: object): number =>
  Object.values(o).reduce(
    (n: number, v) => n + (v && typeof v === "object" ? count(v) : 1),
    0,
  );
const { spext: _own, ...upstreamPart } = branded as Record<string, unknown>;
assert.equal(count(upstreamPart), count(zh));
assert.equal(
  count(brandTranslation("en", en)),
  count(en) + count((brandTranslation("en", en) as { spext: object }).spext),
);

// 译文修正里的键在上游还存在（上游改了键名时这里会报出来）
const missing = (patch: object, base: object, path = ""): string[] =>
  Object.entries(patch).flatMap(([k, v]) => {
    const b = (base as Record<string, unknown>)[k];
    if (b === undefined) return [path + k];
    return v && typeof v === "object"
      ? missing(v, b as object, `${path}${k}.`)
      : [];
  });
assert.deepEqual(missing(zhOverrides, en), []);
assert.deepEqual(missing(zhOverrides, zh), []);
assert.deepEqual(missing(enOverrides, en), []);

// 模式：快捷键冲突的错误翻成「已被「xx」使用」，取消键用上游的名字
const fakeT = ((key: string, opts?: unknown) =>
  typeof opts === "string"
    ? `${key}|${opts}`
    : `${key}${opts ? JSON.stringify(opts) : ""}`) as unknown as TFunction;
assert.equal(
  spextShortcutError(fakeT, "Error: spext-shortcut-conflict:mode:听写:二"),
  'spext.modes.shortcut.conflict{"name":"听写:二"}',
);
assert.equal(
  spextShortcutError(fakeT, "spext-shortcut-conflict:binding:cancel"),
  `spext.modes.shortcut.conflict{"name":"settings.general.shortcut.bindings.cancel.name|cancel"}`,
);
assert.equal(spextShortcutError(fakeT, "Error: Failed to register"), null);
assert.ok(
  (
    en as { settings: { general: { shortcut: { bindings: object } } } }
  ).settings.general.shortcut.bindings.hasOwnProperty("cancel"),
);
// SPEXT 自己的中英文文字键一致
const keys = (o: object, path = ""): string[] =>
  Object.entries(o).flatMap(([k, v]) =>
    v && typeof v === "object" ? keys(v, `${path}${k}.`) : [path + k],
  );
assert.deepEqual(keys(spextZh).sort(), keys(spextEn).sort());

// ---- 同步（M5 工作包 2）----
const has = (o: object, key: string) =>
  key
    .split(".")
    .reduce<unknown>(
      (cur, k) =>
        cur && typeof cur === "object"
          ? (cur as Record<string, unknown>)[k]
          : undefined,
      o,
    ) !== undefined;
const spextHas = (key: string) => {
  assert.ok(key.startsWith("spext."), key);
  const k = key.slice("spext.".length);
  assert.ok(has(spextEn, k), `en missing ${key}`);
  assert.ok(has(spextZh, k), `zh missing ${key}`);
};
const baseView: SyncView = {
  state: "idle",
  server: "https://sync.example.com",
  host: "sync.example.com",
  secure: true,
  device_name: "Mac",
  last_sync_ms: null,
  pending_push: 0,
  error: null,
  clock_skew_ms: 0,
  old_spaces_open: 0,
  upload_pending: false,
  allow_insecure_http: false,
  progress: null,
  last_report: null,
  device_id: "d1",
};
// 每个状态都有文案；上次同步时间带进去
for (const state of [
  "off",
  "idle",
  "syncing",
  "retrying",
  "stopped",
  "key_unavailable",
]) {
  const line = statusLine({ ...baseView, state });
  spextHas(line.key);
}
assert.equal(statusLine(baseView).key, "spext.sync.status.notYet");
const synced = statusLine({ ...baseView, last_sync_ms: 1000 });
assert.ok("at" in synced && synced.at === 1000);
assert.equal(statusLine({ ...baseView, state: "stopped" }).tone, "error");
assert.equal(isEnabled({ ...baseView, state: "off" }), false);
assert.equal(
  isEnabled({ ...baseView, state: "key_unavailable" }),
  true,
  "读不到密钥时不能当成没开",
);
// 每个错误码都有文案，永久性错误还有处理办法；不认识的码有兜底
for (const code of ERROR_CODES) spextHas(errorKey(code));
for (const code of FIX_CODES) spextHas(fixKey(code)!);
assert.equal(errorKey("something_new"), "spext.sync.errors.unknown");
spextHas(errorKey("something_new"));
assert.equal(fixKey("network"), null, "暂时的错误不用用户处理");
// 时间差、旧空间
assert.equal(
  clockSkewWarning({ ...baseView, clock_skew_ms: 4 * 60 * 1000 }),
  false,
);
assert.equal(
  clockSkewWarning({ ...baseView, clock_skew_ms: -6 * 60 * 1000 }),
  true,
);
assert.equal(oldSpaceWarning({ ...baseView, old_spaces_open: 1 }), true);
// 服务器地址：https 可以；http 只能是回环，除非打开了开关
assert.equal(serverAddressProblem("", false), "empty");
assert.equal(serverAddressProblem("sync.example.com", false), "scheme");
assert.equal(serverAddressProblem("ftp://x", false), "scheme");
assert.equal(serverAddressProblem("https://sync.example.com", false), null);
assert.equal(serverAddressProblem("http://127.0.0.1:8787", false), null);
assert.equal(serverAddressProblem("http://localhost:8787", false), null);
assert.equal(serverAddressProblem("http://[::1]:8787", false), null);
assert.equal(
  serverAddressProblem("http://192.168.1.5:8787", false),
  "insecure",
);
assert.equal(serverAddressProblem("http://192.168.1.5:8787", true), null);
assert.equal(
  serverAddressProblem("http://127.0.0.1.evil.com", false),
  "insecure",
);
for (const p of ["empty", "scheme", "insecure"])
  spextHas(`spext.sync.address.${p}`);
assert.equal(pastedKind(" spext://sync/join?v=1&s=x "), "link");
assert.equal(pastedKind("SPEXT1-ABCD"), "code");
assert.equal(pastedKind("hello"), "unknown");
// 预览要提醒的事
const preview: JoinPreviewView = {
  server: "http://127.0.0.1:8787",
  host: "127.0.0.1",
  secure: false,
  same_space: false,
  local_records: 3,
};
assert.deepEqual(previewWarnings(preview), [
  "spext.sync.join.insecure",
  "spext.sync.join.willUpload",
]);
assert.deepEqual(
  previewWarnings({ ...preview, secure: true, local_records: 0 }),
  [],
);
assert.deepEqual(
  previewWarnings({ ...preview, secure: true, same_space: true }),
  ["spext.sync.join.sameSpace"],
);
previewWarnings(preview).forEach(spextHas);
spextHas("spext.sync.join.sameSpace");
// 历史页
assert.equal(noAudioKey({ remote: true }), "spext.sync.history.remote");
assert.equal(noAudioKey({ remote: false }), "spext.history.audioGone");
assert.equal(noAudioKey(undefined), "spext.history.audioGone");
spextHas(noAudioKey({ remote: true }));
assert.equal(syncChangedHistory(["term", "entry_edit"]), true);
assert.equal(syncChangedHistory(["term", "pair"]), false);
assert.equal(syncChangedSettings(["prompt"]), true);
assert.equal(syncChangedSettings(["entry"]), false);
// 加入的状态机：不经过预览不能加入
const err = { code: "network", transient: true, detail: null };
const run = (...actions: Parameters<typeof joinReducer>[1][]): JoinState =>
  actions.reduce(joinReducer, JOIN_START);
assert.equal(canConfirmJoin(JOIN_START), false);
assert.equal(run({ type: "confirm" }).step, "input", "没预览不能确认");
assert.equal(run({ type: "submit" }, { type: "confirm" }).step, "previewing");
const previewed = run({ type: "submit" }, { type: "previewed", preview });
assert.equal(previewed.step, "preview");
assert.ok(
  previewed.step === "preview" && previewed.uploadExisting,
  "默认上传已有数据",
);
assert.equal(canConfirmJoin(previewed), true);
const skip = joinReducer(previewed, {
  type: "toggleUpload",
  uploadExisting: false,
});
assert.ok(skip.step === "preview" && !skip.uploadExisting);
const joining = joinReducer(skip, { type: "confirm" });
assert.equal(joining.step, "joining");
assert.equal(canConfirmJoin(joining), false, "加入中不能再点");
assert.equal(
  joinReducer(joining, { type: "cancel" }).step,
  "joining",
  "加入中不能取消",
);
assert.equal(joinReducer(joining, { type: "joined" }).step, "done");
const failed = joinReducer(joining, { type: "failed", error: err });
assert.equal(failed.step, "error");
assert.equal(
  joinReducer(failed, { type: "confirm" }).step,
  "error",
  "失败后要重新预览",
);
assert.equal(joinReducer(failed, { type: "back" }).step, "input");
assert.equal(
  run({ type: "submit" }, { type: "failed", error: err }).step,
  "error",
);
assert.equal(joinReducer(previewed, { type: "cancel" }).step, "input");
// 「previewed」只在「previewing」这一步收（迟到的预览结果不能把取消了的流程拉回来）
assert.equal(
  joinReducer(JOIN_START, { type: "previewed", preview }).step,
  "input",
);

// 自建识别翻译服务：设成默认并且同意过上传才算启用（和后端 AsrSettings::gateway 一致）
{
  const provider = (id: string, kind: AsrProvider["kind"]): AsrProvider => ({
    id,
    kind,
    name: id,
    base_url: "https://asr.example.com",
    model: "",
  });
  const providers = [
    provider("own", "gateway"),
    provider("other", "openai_compatible"),
  ];
  const active = (default_route: string, consented_at: number | null = 1) =>
    activeGateway({ providers, default_route, consented_at })?.id ?? null;
  assert.equal(active(onlineRoute("own")), "own");
  assert.equal(active(onlineRoute("own"), null), null);
  assert.equal(active(onlineRoute("other")), null);
  assert.equal(active(onlineRoute("gone")), null);
  assert.equal(active("local"), null);
}
// 自带的校正提示词由自建服务做，用户自己的提示词要 LLM
{
  const prompts = ["spext_correct_zh", "email"].map((id) => ({
    id,
    name: id,
    prompt: "",
  }));
  const own = (mode: Partial<Mode>, selected = "spext_correct_zh") =>
    usesOwnPrompt(
      { id: "m", name: "m", post_process: true, ...mode },
      prompts,
      selected,
    );
  assert.equal(own({}), false);
  assert.equal(own({}, "email"), true);
  assert.equal(own({ prompt_id: "email" }), true);
  assert.equal(own({ prompt_id: "deleted" }), false);
  assert.equal(own({ prompt_id: "email", post_process: false }), false);
  assert.equal(own({ prompt_id: "email", target_language: "en" }), false);
}

console.log("spext: all assertions passed");
