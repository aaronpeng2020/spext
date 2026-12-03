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
import { spextShortcutError } from "./modes/shortcutErrors";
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

console.log("spext: all assertions passed");
