#!/usr/bin/env bun
/**
 * 重新生成第三方许可证清单（SPEXT）。
 *
 * 生成：
 *   docs/licenses/rust.md      桌面端（src-tauri，含 crates/spext-core、spext-llm、spext-sync、spext-assist-win）
 *                              和 iOS（crates/spext-ffi）编进程序的 Rust 依赖：按许可证分组的清单 + 许可证全文
 *   docs/licenses/frontend.md  打进前端包（Vite 构建产物）的 npm 包：清单 + 许可证全文
 *   docs/licenses/native.md    llama.cpp（llama-server）和它自带的库、transcribe.cpp、Silero VAD、jieba 词典、Noto 字体、
 *                              Handy、hex 的许可证全文（llama.cpp 的源码取自 build-llama-server.sh 的缓存，没有就不更新这个文件）
 *   THIRD_PARTY_NOTICES.md     只改 `<!-- BEGIN GENERATED ... -->` 和 `<!-- END GENERATED -->` 之间的统计，其余是手写的
 *
 * 依赖的工具（都不用另装）：
 *   - bun（跑本脚本）
 *   - Rust 工具链的 cargo：`cargo metadata --format-version 1 --frozen --filter-platform <目标>`，
 *     不联网、不改 Cargo.lock；依赖的源码要已经在 ~/.cargo/registry、~/.cargo/git 里（编过一次或 `cargo fetch` 过）
 *   - node_modules 里的 vite：把前端构建到临时目录、带 sourcemap，按 sourcemap 里的路径找出真正打进包的 npm 包
 *   - node_modules 里的 prettier：生成完格式化 THIRD_PARTY_NOTICES.md
 *   - llama.cpp 的源码：`crates/spext-llm/build-llama-server.sh` 下载到 ~/.cache/spext-llm-build/llama.cpp-<版本>/（可用 SPEXT_LLM_WORK 改）
 *   - scripts/spext/license-texts/：包里没带全文时补的 SPDX 标准文本，和 Noto 字体用的 OFL-1.1
 *
 * 运行（仓库根目录）：
 *   source ~/.cargo/env && bun scripts/spext/third-party-licenses.ts
 *   bun scripts/spext/third-party-licenses.ts --check   # 只检查生成的文件是不是最新，不写文件（不一致时退出码 1）
 *
 * 取舍：
 *   - 桌面端只算发布的两个平台（macOS Apple 芯片、Windows x64，见 docs/m7.md），iOS 算 aarch64-apple-ios。
 *   - 「随应用分发」= 从根包出发只走 normal 依赖边能到的包（含过程宏，保守起见算进来）；
 *     build-dependencies 和它们带进来的包单列成「只在编译时用」，不附全文；dev-dependencies 不算。
 *   - 许可证表达式里有 OR 的，按 MIT > Apache-2.0 > BSD > ISC > … 的顺序选一个，只附选中的那份全文。
 *   - 同一份许可证正文只放一次：去掉版权行后按正文分组，版权行逐包列在正文上面
 *     （MIT、BSD 要求保留版权声明）。NOTICE / 第三方声明文件逐份原样附上。
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
  mkdirSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { basename, dirname, join, relative, resolve } from "node:path";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = resolve(HERE, "../..");
const CHECK = process.argv.includes("--check");
const GH = "https://github.com/aaronpeng2020/spext/blob/main";

// ---------------------------------------------------------------- 许可证表达式

/** 选 OR 里的哪一个：越靠前越优先；没列出的排在最后。 */
const PREFERENCE = [
  "MIT",
  "MIT-0",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-3-Clause",
  "BSD-2-Clause",
  "0BSD",
  "ISC",
  "Zlib",
  "Unicode-3.0",
  "Unicode-DFS-2016",
  "BSL-1.0",
  "CC0-1.0",
  "Unlicense",
  "MPL-2.0",
  "LGPL-2.1-or-later",
  "LGPL-3.0",
];

/** 宽松许可证：和 MIT 分发没有冲突，只要求保留声明。其余的在报告里标出来。 */
const PERMISSIVE = new Set([
  "MIT",
  "MIT-0",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "0BSD",
  "ISC",
  "Zlib",
  "Unicode-3.0",
  "Unicode-DFS-2016",
  "BSL-1.0",
  "CC0-1.0",
  "Unlicense",
  "Python-2.0",
  "BlueOak-1.0.0",
  "CC-BY-4.0",
  "CDLA-Permissive-2.0",
]);

/**
 * Cargo.toml / package.json 里没写 license、要手工补的包（补的依据写在注释里）。
 * tauri-nspanel：git 依赖，Cargo.toml 没写；仓库根目录有 LICENSE_MIT、LICENSE_APACHE-2.0，
 * package.json 写 "MIT or APACHE-2.0"，README 写 "MIT or MIT/Apache 2.0 where applicable"。
 */
const LICENSE_OVERRIDES: Record<string, string> = {
  "tauri-nspanel": "MIT OR Apache-2.0",
};

type Expr = { op: "id"; id: string } | { op: "and" | "or"; args: Expr[] };

function parseExpr(raw: string): Expr {
  // 老式写法 "MIT/Apache-2.0" 当 OR
  const src = raw.replace(/\s*\/\s*/g, " OR ");
  const toks = src.match(/\(|\)|[^\s()]+/g) ?? [];
  let i = 0;
  const peek = () => toks[i];
  function primary(): Expr {
    if (peek() === "(") {
      i++;
      const e = orExpr();
      if (peek() === ")") i++;
      return e;
    }
    let id = toks[i++] ?? "NOASSERTION";
    if (peek() === "WITH") {
      i++;
      id = `${id} WITH ${toks[i++]}`;
    }
    return { op: "id", id };
  }
  function andExpr(): Expr {
    const args = [primary()];
    while (peek() === "AND") {
      i++;
      args.push(primary());
    }
    return args.length === 1 ? args[0] : { op: "and", args };
  }
  function orExpr(): Expr {
    const args = [andExpr()];
    while (peek() === "OR") {
      i++;
      args.push(andExpr());
    }
    return args.length === 1 ? args[0] : { op: "or", args };
  }
  return orExpr();
}

const rank = (id: string) => {
  const r = PREFERENCE.indexOf(id);
  return r < 0 ? PREFERENCE.length : r;
};

/**
 * 选定后要遵守的许可证（AND 全要，OR 选一支）。给了 avail（包里实际带的许可证文件的种类）时，
 * 优先选文本齐全的那支，再按 PREFERENCE 的顺序。
 */
function chosen(e: Expr, avail?: Set<string>): string[] {
  if (e.op === "id") return [e.id];
  if (e.op === "and")
    return [...new Set(e.args.flatMap((a) => chosen(a, avail)))];
  const alts = e.args.map((a) => chosen(a, avail));
  const missingText = (ids: string[]) =>
    avail ? ids.filter((id) => !avail.has(familyOf(id))).length : 0;
  alts.sort(
    (a, b) =>
      missingText(a) - missingText(b) ||
      Math.max(...a.map(rank)) - Math.max(...b.map(rank)) ||
      a.length - b.length,
  );
  return alts[0];
}

/** 规范化：OR 两边排序，方便分组（"Apache-2.0 OR MIT" 和 "MIT OR Apache-2.0" 算一组） */
function normalizeExpr(raw: string): string {
  const fmt = (e: Expr, top = true): string => {
    if (e.op === "id") return e.id;
    const parts = e.args.map((a) => fmt(a, false));
    if (e.op === "or")
      parts.sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
    const s = parts.join(e.op === "or" ? " OR " : " AND ");
    return top ? s : `(${s})`;
  };
  return fmt(parseExpr(raw));
}

// ---------------------------------------------------------------- 许可证文件

const LICENSE_FILE =
  /^(licen[cs]e|copying|copyright|notice|unlicense|third[-_]party|authors\.md$)/i;
const NOTICE_FILE = /^(notice|third[-_]party|copyright|authors)/i;

/** 从正文判断是哪几种许可证（一个文件里可能写了两种，比如 chrono 的 LICENSE.txt）；判断不出返回空数组。 */
function classify(text: string, file: string): string[] {
  // 正文常常折行，先把空白（含注释前缀）压成一个空格再匹配
  const t = text
    .replace(/^[ \t]*(\/\/+|#+|\*+|;+|--)/gm, " ")
    .replace(/[\s*]+/g, " ");
  const f = file.toLowerCase();
  const kinds: string[] = [];
  if (/mozilla public license/i.test(t) && /version 2\.0/i.test(t))
    kinds.push("MPL-2.0");
  if (/apache license\s*,?\s*version 2\.0/i.test(t))
    kinds.push(
      /llvm exceptions?/i.test(t)
        ? "Apache-2.0 WITH LLVM-exception"
        : "Apache-2.0",
    );
  // 只认标题（"GNU GENERAL PUBLIC LICENSE Version 3"）；MPL 正文里提到 GPL 的地方带逗号，不算
  if (/GNU LESSER GENERAL PUBLIC LICENSE Version/.test(t)) kinds.push("LGPL");
  else if (/GNU (AFFERO )?GENERAL PUBLIC LICENSE Version/.test(t))
    kinds.push("GPL");
  if (/boost software license/i.test(t)) kinds.push("BSL-1.0");
  if (
    /unicode/i.test(t) &&
    /data files and (any associated documentation|software)/i.test(t)
  )
    kinds.push("Unicode");
  if (
    /this is free and unencumbered software released into the public domain/i.test(
      t,
    )
  )
    kinds.push("Unlicense");
  if (/creative commons legal code|CC0 1\.0 universal/i.test(t))
    kinds.push("CC0-1.0");
  if (/community data license agreement/i.test(t))
    kinds.push("CDLA-Permissive-2.0");
  // BSL、Unicode 的正文也以 "Permission is hereby granted, free of charge" 开头
  const mitLike = !kinds.includes("BSL-1.0") && !kinds.includes("Unicode");
  if (mitLike && /permission is hereby granted, free of charge/i.test(t))
    kinds.push(/above copyright notice/i.test(t) ? "MIT" : "MIT-0");
  if (
    /permission to use, copy, modify, and\/or distribute this software/i.test(t)
  )
    kinds.push(/above copyright notice/i.test(t) ? "ISC" : "0BSD");
  if (/this software is provided 'as-is'/i.test(t)) kinds.push("Zlib");
  if (
    /redistribution and use (of this software )?in source and binary forms/i.test(
      t,
    )
  )
    kinds.push(
      /neither the name|the names? of (its|the|any) contributors/i.test(t)
        ? "BSD-3-Clause"
        : "BSD-2-Clause",
    );
  if (!kinds.length && /\bmit\b/.test(f)) kinds.push("MIT");
  if (!kinds.length && f.includes("apache")) kinds.push("Apache-2.0");
  return kinds;
}

/** 许可证 id 对应 classify 的结果 */
function familyOf(id: string): string {
  if (id.startsWith("LGPL")) return "LGPL";
  if (id.startsWith("GPL") || id.startsWith("AGPL")) return "GPL";
  if (id.startsWith("Unicode")) return "Unicode";
  return id;
}

/**
 * -sys 包里附带、但按我们的特性不会编进去的 C 库的许可证文件。
 * libsqlite3-sys：rusqlite 开的是 `bundled`（编 sqlite3/，SQLite 是公有领域、没有许可证文件），不是 `bundled-sqlcipher`。
 */
const NESTED_SKIP = ["/libsqlite3-sys-0.35.0/sqlcipher/LICENSE"];

function walkLicenseFiles(dir: string, depth: number): string[] {
  const out: string[] = [];
  let entries: string[] = [];
  try {
    entries = readdirSync(dir);
  } catch {
    return out;
  }
  for (const e of entries.sort()) {
    const p = join(dir, e);
    let st;
    try {
      st = statSync(p);
    } catch {
      continue;
    }
    if (st.isFile() && LICENSE_FILE.test(e) && st.size < 256 * 1024)
      out.push(p);
    else if (st.isDirectory() && /^licen[cs]es$/i.test(e))
      // REUSE 风格的 LICENSES/ 目录（enum-map 等）：里面的文件名就是许可证 id
      for (const f of readdirSync(p).sort()) {
        const fp = join(p, f);
        if (statSync(fp).isFile() && statSync(fp).size < 256 * 1024)
          out.push(fp);
      }
    else if (
      st.isDirectory() &&
      depth > 0 &&
      !/^(\.|tests?$|examples?$|benches$|docs?$|node_modules$|target$|fuzz$|testdata$)/i.test(
        e,
      )
    )
      out.push(...walkLicenseFiles(p, depth - 1));
  }
  return out;
}

const COPYRIGHT_LINE =
  /^[\s#*/;-]*(?:copyright\b[^a-z]*?(?:\(c\)|©|\d{4}|by\b|[A-Z])|\(c\)\s*\d{4}|©\s*\d{4}|portions copyright)/i;

function splitCopyright(text: string): { copyrights: string[]; body: string } {
  const copyrights: string[] = [];
  const body: string[] = [];
  for (const line of text.replace(/\r\n?/g, "\n").split("\n")) {
    if (
      COPYRIGHT_LINE.test(line) &&
      !/\[yyyy\]|\{yyyy\}|<year>|\[year\]|copyright owner|copyright notice|copyright holders?\b|copyright license|copyright statement/i.test(
        line,
      ) &&
      line.trim().length < 200
    )
      copyrights.push(line.trim().replace(/^[#*/;\s-]+/, ""));
    else body.push(line);
  }
  return {
    copyrights,
    body: body
      .join("\n")
      .replace(/^\s*\n/, "")
      .trimEnd(),
  };
}

const bodyKey = (body: string) =>
  body
    .replace(/^\s*(the\s+)?mit license(\s*\(mit\))?\s*$/gim, "")
    .replace(/[`*_#>"'“”‘’]/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .toLowerCase();

// ---------------------------------------------------------------- 统一的数据结构

type Entry = {
  name: string;
  version: string;
  license: string; // 原样的表达式（没写的是 ""）
  repo: string;
  where: string[]; // 用在哪些平台 / 产物
  dir: string;
  authors: string[];
  via: string; // 是谁带进来的（从根到它的一条路径）
  extraFiles?: string[]; // 除了包根目录，还要看的许可证文件
  deep: boolean; // 自带 C/C++ 源码的 -sys 包：往下找几层许可证文件
};

type TextGroup = {
  kind: string;
  text: string;
  users: { pkg: string; copyrights: string[] }[];
};

type Collected = {
  groups: Map<string, TextGroup>;
  notices: { pkg: string; file: string; text: string }[];
  missing: { e: Entry; ids: string[] }[];
};

function collectTexts(
  entries: Entry[],
  rootForRel: (e: Entry, f: string) => string,
): Collected {
  const groups = new Map<string, TextGroup>();
  const notices: Collected["notices"] = [];
  const noticeSeen = new Set<string>();
  const missing: Collected["missing"] = [];
  for (const e of entries) {
    const pkg = `${e.name} ${e.version}`;
    const files = [
      ...new Set([
        ...walkLicenseFiles(e.dir, e.deep ? 3 : 0),
        ...(e.extraFiles ?? []),
      ]),
    ];
    const read = files
      .filter((f) => !NESTED_SKIP.some((x) => f.endsWith(x)))
      .flatMap((f) => {
        try {
          const text = readFileSync(f, "utf8");
          if (!text.trim() || text.includes("\u0000")) return [];
          const inLicensesDir =
            /^licen[cs]es$/i.test(basename(dirname(f))) &&
            dirname(dirname(f)) === e.dir;
          return [
            {
              f,
              text,
              kinds: classify(text, basename(f)),
              nested: dirname(f) !== e.dir && !inLicensesDir,
            },
          ];
        } catch {
          return [];
        }
      });
    const avail = new Set(
      read.filter((r) => !r.nested).flatMap((r) => r.kinds),
    );
    const want = e.license
      ? chosen(parseExpr(e.license), avail).map(familyOf)
      : [];
    const covered = new Set<string>();
    for (const { f, text, kinds, nested } of read) {
      const isNotice =
        NOTICE_FILE.test(basename(f)) &&
        (!kinds.length || /notice/i.test(basename(f)));
      if (isNotice || (!kinds.length && !nested)) {
        const k = bodyKey(text);
        if (noticeSeen.has(k)) continue;
        noticeSeen.add(k);
        notices.push({ pkg, file: rootForRel(e, f), text: text.trimEnd() });
        continue;
      }
      if (!kinds.length) continue;
      // 选了 MIT 就不附 LICENSE-APACHE；嵌套目录里的（-sys 包自带的 C 库）都附上
      if (!nested && want.length && !kinds.some((k) => want.includes(k)))
        continue;
      for (const k of kinds) covered.add(k);
      const kind = kinds.join(" + ");
      const { copyrights, body } = splitCopyright(text);
      const key = `${kind}\u0000${bodyKey(body)}`;
      let g = groups.get(key);
      if (!g) {
        g = { kind, text: body, users: [] };
        groups.set(key, g);
      }
      const label = nested ? `${pkg}（${rootForRel(e, f)}）` : pkg;
      g.users.push({ pkg: label, copyrights });
    }
    const lacking = want.filter((w) => !covered.has(w) && w !== "NOASSERTION");
    if (lacking.length || !e.license)
      missing.push({ e, ids: lacking.length ? lacking : ["(没写许可证)"] });
  }
  return { groups, notices, missing };
}

// ---------------------------------------------------------------- Markdown

const esc = (s: string) => s.replace(/\|/g, "\\|").replace(/\n/g, " ");

function fence(text: string): string {
  const runs = text.match(/`+|~+/g) ?? [];
  const n = Math.max(3, ...runs.map((r) => r.length + 1));
  const f = "~".repeat(n);
  return `${f}text\n${text}\n${f}`;
}

function anchor(s: string): string {
  return s
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .trim()
    .replace(/\s+/g, "-");
}

function packageTables(entries: Entry[], whereHeader: string): string {
  const byLic = new Map<string, Entry[]>();
  for (const e of entries) {
    const k = e.license ? normalizeExpr(e.license) : "（没写许可证）";
    byLic.set(k, [...(byLic.get(k) ?? []), e]);
  }
  const keys = [...byLic.keys()].sort(
    (a, b) => byLic.get(b)!.length - byLic.get(a)!.length || a.localeCompare(b),
  );
  const out: string[] = [];
  out.push("| 许可证 | 包数 |", "| --- | ---: |");
  for (const k of keys)
    out.push(`| [${esc(k)}](#${anchor(k)}) | ${byLic.get(k)!.length} |`);
  out.push("");
  for (const k of keys) {
    out.push(`### ${k}`, "");
    out.push(
      `| 包 | 版本 | 许可证表达式 | ${whereHeader} | 仓库 |`,
      "| --- | --- | --- | --- | --- |",
    );
    for (const e of byLic
      .get(k)!
      .sort(
        (a, b) =>
          a.name.localeCompare(b.name) || a.version.localeCompare(b.version),
      ))
      out.push(
        `| ${esc(e.name)} | ${esc(e.version)} | ${esc(e.license || "—")} | ${esc(e.where.join("、"))} | ${e.repo ? `<${e.repo}>` : "—"} |`,
      );
    out.push("");
  }
  return out.join("\n");
}

function textsSection(c: Collected): string {
  const out: string[] = [];
  const groups = [...c.groups.values()].sort(
    (a, b) => a.kind.localeCompare(b.kind) || b.users.length - a.users.length,
  );
  out.push("## 许可证全文", "");
  out.push(
    "同一份正文只放一次；正文上面逐包列出它们自己的版权行（从各包的许可证文件里原样摘出，没有版权行的包只列包名）。",
    "",
  );
  let n = 0;
  for (const g of groups) {
    n++;
    out.push(`### ${n}. ${g.kind}（${g.users.length} 个包）`, "");
    for (const u of g.users.sort((a, b) => a.pkg.localeCompare(b.pkg))) {
      const cr = [...new Set(u.copyrights)];
      out.push(`- ${esc(u.pkg)}${cr.length ? `：${esc(cr.join("；"))}` : ""}`);
    }
    out.push("", fence(g.text), "");
  }
  if (c.notices.length) {
    out.push(
      "## NOTICE 和第三方声明文件",
      "",
      "下面这些文件按原样附上（Apache-2.0 要求随附 NOTICE）。",
      "",
    );
    for (const nt of c.notices)
      out.push(`### ${nt.pkg}：${nt.file}`, "", fence(nt.text), "");
  }
  if (c.missing.length) {
    const have = new Set(
      [...c.groups.values()].flatMap((g) => g.kind.split(" + ")),
    );
    const absent = [...new Set(c.missing.flatMap((m) => m.ids))].filter(
      (id) => !have.has(id) && !id.startsWith("("),
    );
    // 一份全文都没收进来的，用 scripts/spext/license-texts/<id>.txt 里的 SPDX 标准文本补上
    for (const id of absent) {
      const tpl = join(HERE, "license-texts", `${id}.txt`);
      if (!existsSync(tpl)) {
        console.warn(
          `警告：${id} 一份全文都没有，也没有 ${relative(ROOT, tpl)}，请补上标准文本`,
        );
        continue;
      }
      const users = c.missing
        .filter((m) => m.ids.includes(id))
        .map((m) => `${m.e.name} ${m.e.version}`);
      out.push(
        `### ${id}（SPDX 标准文本，包里没带）`,
        "",
        `用在：${users.join("、")}。版权行见下表。`,
        "",
        fence(readFileSync(tpl, "utf8").trimEnd()),
        "",
      );
    }
    out.push(
      "## 包里没带许可证文件的",
      "",
      "这些包的发布包里找不到对应许可证的文件（或者没写许可证），版权行按包的作者字段补；许可证正文见上面同类的全文。",
      "",
      "| 包 | 版本 | 许可证表达式 | 缺的文本 | 作者（当版权人） | 仓库 |",
      "| --- | --- | --- | --- | --- | --- |",
    );
    for (const m of c.missing)
      out.push(
        `| ${esc(m.e.name)} | ${esc(m.e.version)} | ${esc(m.e.license || "—")} | ${esc(m.ids.join("、"))} | ${esc(m.e.authors.join("、") || "—")} | ${m.e.repo ? `<${m.e.repo}>` : "—"} |`,
      );
    out.push("");
  }
  return out.join("\n");
}

function attention(entries: Entry[]): Entry[] {
  return entries.filter((e) => {
    if (!e.license) return true;
    return chosen(parseExpr(e.license)).some((id) => !PERMISSIVE.has(id));
  });
}

function attentionTable(list: Entry[]): string {
  if (!list.length) return "（没有）\n";
  const out = [
    "| 包 | 版本 | 许可证表达式 | 用在 | 被谁引入（一条依赖路径） |",
    "| --- | --- | --- | --- | --- |",
  ];
  for (const e of list)
    out.push(
      `| ${esc(e.name)} | ${esc(e.version)} | ${esc(e.license || "（没写）")} | ${esc(e.where.join("、"))} | ${esc(e.via)} |`,
    );
  return out.join("\n") + "\n";
}

// ---------------------------------------------------------------- Rust

type CargoPkg = {
  id: string;
  name: string;
  version: string;
  license: string | null;
  license_file: string | null;
  repository: string | null;
  homepage: string | null;
  source: string | null;
  links: string | null;
  authors: string[];
  manifest_path: string;
  targets: { kind: string[] }[];
};
type CargoMeta = {
  packages: CargoPkg[];
  resolve: {
    root: string;
    nodes: {
      id: string;
      deps: { pkg: string; dep_kinds: { kind: string | null }[] }[];
    }[];
  };
};

function cargoMetadata(dir: string, target: string): CargoMeta {
  const r = spawnSync(
    "cargo",
    [
      "metadata",
      "--format-version",
      "1",
      "--frozen",
      "--filter-platform",
      target,
    ],
    { cwd: join(ROOT, dir), encoding: "utf8", maxBuffer: 512 * 1024 * 1024 },
  );
  if (r.status !== 0) {
    throw new Error(
      `cargo metadata 失败（${dir}，${target}）：\n${r.stderr}\n` +
        "没装 Rust 先 `source ~/.cargo/env`；依赖源码不在本机时先在该目录跑一次 `cargo fetch --locked`。",
    );
  }
  return JSON.parse(r.stdout);
}

/**
 * `cargo tree` 按 resolver 2 算特性，比 `cargo metadata` 的 resolve 准（后者把编译期用到的特性也并进来）。
 * 返回 "name vX.Y.Z" 的集合。no-proc-macro：去掉过程宏和只被过程宏用的包，剩下的才链接进程序。
 */
function cargoTree(dir: string, target: string, edges: string): Set<string> {
  const r = spawnSync(
    "cargo",
    [
      "tree",
      "--frozen",
      "-e",
      edges,
      "--target",
      target,
      "--prefix",
      "none",
      "-f",
      "{p}",
    ],
    { cwd: join(ROOT, dir), encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
  );
  if (r.status !== 0)
    throw new Error(`cargo tree 失败（${dir}，${target}）：\n${r.stderr}`);
  const out = new Set<string>();
  for (const line of r.stdout.split("\n")) {
    const m = line.match(/^(\S+) v(\S+)/);
    if (m) out.add(`${m[1]} v${m[2]}`);
  }
  return out;
}

type RustTarget = { dir: string; triple: string; label: string };

const RUST_TARGETS: RustTarget[] = [
  { dir: "src-tauri", triple: "aarch64-apple-darwin", label: "macOS" },
  { dir: "src-tauri", triple: "x86_64-pc-windows-msvc", label: "Windows" },
  { dir: "crates/spext-ffi", triple: "aarch64-apple-ios", label: "iOS" },
];

type RustInfo = {
  shipped: Map<string, Entry>;
  buildOnly: Map<string, Entry>;
  lockSha: Record<string, string>;
};

function crateRepo(p: CargoPkg): string {
  if (p.repository) return p.repository.replace(/\.git$/, "");
  if (p.source?.startsWith("git+"))
    return p.source.replace(/^git\+/, "").replace(/[?#].*$/, "");
  if (p.homepage) return p.homepage;
  return `https://crates.io/crates/${p.name}`;
}

const stripEmail = (a: string) => a.replace(/\s*<[^>]*>/g, "").trim();

function collectRust(): RustInfo {
  const shipped = new Map<string, Entry>();
  const buildOnly = new Map<string, Entry>();
  for (const t of RUST_TARGETS) {
    const m = cargoMetadata(t.dir, t.triple);
    const pkgs = new Map(m.packages.map((p) => [p.id, p]));
    const nodes = new Map(m.resolve.nodes.map((n) => [n.id, n]));
    const name = (id: string) => pkgs.get(id)!.name;

    // 随应用分发：只走 normal 边。记下第一次走到它的父节点，好给出一条依赖路径。
    const parent = new Map<string, string | null>([[m.resolve.root, null]]);
    const queue = [m.resolve.root];
    while (queue.length) {
      const id = queue.shift()!;
      for (const d of nodes.get(id)?.deps ?? []) {
        if (!d.dep_kinds.some((k) => k.kind === null)) continue;
        if (parent.has(d.pkg)) continue;
        parent.set(d.pkg, id);
        queue.push(d.pkg);
      }
    }
    const pathTo = (id: string) => {
      const chain: string[] = [];
      for (let cur: string | null = id; cur; cur = parent.get(cur) ?? null)
        chain.unshift(name(cur));
      return chain.join(" → ");
    };
    // 只在编译时用：从上面这些包的 build 边出发，再走 normal / build 边
    const build = new Set<string>();
    const bq: string[] = [];
    for (const id of parent.keys())
      for (const d of nodes.get(id)?.deps ?? [])
        if (
          d.dep_kinds.some((k) => k.kind === "build") &&
          !parent.has(d.pkg) &&
          !build.has(d.pkg)
        ) {
          build.add(d.pkg);
          bq.push(d.pkg);
        }
    while (bq.length) {
      const id = bq.shift()!;
      for (const d of nodes.get(id)?.deps ?? []) {
        if (!d.dep_kinds.some((k) => k.kind === null || k.kind === "build"))
          continue;
        if (parent.has(d.pkg) || build.has(d.pkg)) continue;
        build.add(d.pkg);
        bq.push(d.pkg);
      }
    }

    const normalSet = cargoTree(t.dir, t.triple, "normal");
    const linkedSet = cargoTree(t.dir, t.triple, "normal,no-proc-macro");
    const add = (into: Map<string, Entry>, id: string, via: string) => {
      const p = pkgs.get(id)!;
      if (p.source === null) return; // 仓库里自己的 crate（handy、spext-*）
      const key = `${p.name}@${p.version}@${p.source}`;
      const tag = `${p.name} v${p.version}`;
      // 过程宏和只被过程宏用的包：会编译，但不链接进程序
      const label =
        into === buildOnly || linkedSet.has(tag)
          ? t.label
          : `${t.label}（编译期）`;
      const ex = into.get(key);
      if (ex) {
        if (!ex.where.includes(label)) ex.where.push(label);
        return;
      }
      const dir = dirname(p.manifest_path);
      into.set(key, {
        name: p.name,
        version: p.version,
        license: p.license ?? LICENSE_OVERRIDES[p.name] ?? "",
        repo: crateRepo(p),
        where: [label],
        dir,
        authors: p.authors.map(stripEmail).filter(Boolean),
        via,
        extraFiles: p.license_file ? [resolve(dir, p.license_file)] : [],
        deep: !!p.links || p.name.endsWith("-sys"),
      });
    };
    for (const id of parent.keys()) {
      const p = pkgs.get(id)!;
      // cargo metadata 走得到、cargo tree -e normal 里没有的：只是特性并集带出来的，按编译期算
      if (normalSet.has(`${p.name} v${p.version}`))
        add(shipped, id, pathTo(id));
      else add(buildOnly, id, "");
    }
    for (const id of build) add(buildOnly, id, "");
  }
  for (const k of shipped.keys()) buildOnly.delete(k);
  const lockSha: Record<string, string> = {};
  for (const dir of new Set(RUST_TARGETS.map((t) => t.dir))) {
    lockSha[dir] = createHash("sha256")
      .update(readFileSync(join(ROOT, dir, "Cargo.lock")))
      .digest("hex")
      .slice(0, 12);
  }
  return { shipped, buildOnly, lockSha };
}

// ---------------------------------------------------------------- 前端

type NpmPkg = {
  name: string;
  version: string;
  license?: string | { type: string };
  licenses?: { type: string }[];
  repository?: string | { url: string };
  homepage?: string;
  author?: string | { name: string };
  dependencies?: Record<string, string>;
};

function npmLicense(p: NpmPkg): string {
  if (typeof p.license === "string")
    return p.license.replace(/^\((.*)\)$/, "$1");
  if (p.license && typeof p.license === "object") return p.license.type;
  if (Array.isArray(p.licenses))
    return p.licenses.map((l) => l.type).join(" OR ");
  return "";
}

function npmRepo(p: NpmPkg): string {
  let r = typeof p.repository === "string" ? p.repository : p.repository?.url;
  if (!r) return p.homepage ?? `https://www.npmjs.com/package/${p.name}`;
  r = r
    .replace(/^git\+/, "")
    .replace(/\.git$/, "")
    .replace(/^git:\/\//, "https://");
  if (/^[\w-]+\/[\w.-]+$/.test(r)) r = `https://github.com/${r}`;
  if (r.startsWith("github:")) r = `https://github.com/${r.slice(7)}`;
  r = r.replace(/^ssh:\/\/git@github\.com\//, "https://github.com/");
  return r;
}

/** 构建一次前端（输出到临时目录，带 sourcemap），返回打进包里的 npm 包目录。 */
function bundledNpmDirs(): { dirs: Set<string>; viteVersion: string } {
  const out = mkdtempSync(join(tmpdir(), "spext-licenses-vite-"));
  try {
    const vite = join(ROOT, "node_modules/.bin/vite");
    const r = spawnSync(
      vite,
      [
        "build",
        "--outDir",
        out,
        "--emptyOutDir",
        "--sourcemap",
        "--logLevel",
        "error",
      ],
      {
        cwd: ROOT,
        encoding: "utf8",
        maxBuffer: 64 * 1024 * 1024,
      },
    );
    if (r.status !== 0)
      throw new Error(`vite build 失败：\n${r.stderr}\n${r.stdout}`);
    const dirs = new Set<string>();
    const walk = (d: string) => {
      for (const e of readdirSync(d)) {
        const p = join(d, e);
        if (statSync(p).isDirectory()) walk(p);
        else if (e.endsWith(".map")) {
          const map = JSON.parse(readFileSync(p, "utf8")) as {
            sources: string[];
            sourceRoot?: string;
          };
          for (const s of map.sources) {
            const abs = resolve(dirname(p), map.sourceRoot ?? "", s);
            const i = abs.lastIndexOf("/node_modules/");
            if (i < 0) continue;
            const rest = abs.slice(i + "/node_modules/".length).split("/");
            const nm = rest[0].startsWith("@")
              ? `${rest[0]}/${rest[1]}`
              : rest[0];
            dirs.add(join(abs.slice(0, i), "node_modules", nm));
          }
        }
      }
    };
    walk(out);
    const viteVersion = JSON.parse(
      readFileSync(join(ROOT, "node_modules/vite/package.json"), "utf8"),
    ).version;
    return { dirs, viteVersion };
  } finally {
    rmSync(out, { recursive: true, force: true });
  }
}

/** sourcemap 记不到、但确实打进去了的：tailwindcss 生成的 CSS（含 preflight） */
const NPM_ALWAYS = ["tailwindcss"];

function collectFrontend(): { entries: Entry[]; viteVersion: string } {
  const { dirs, viteVersion } = bundledNpmDirs();
  for (const n of NPM_ALWAYS) dirs.add(join(ROOT, "node_modules", n));
  const rootPkg = JSON.parse(
    readFileSync(join(ROOT, "package.json"), "utf8"),
  ) as NpmPkg;
  const direct = new Set(Object.keys(rootPkg.dependencies ?? {}));
  // 依赖路径：从 package.json 的 dependencies 出发找一条
  const byName = new Map<string, NpmPkg>();
  for (const d of dirs) {
    const pj = join(d, "package.json");
    if (existsSync(pj))
      byName.set(
        JSON.parse(readFileSync(pj, "utf8")).name,
        JSON.parse(readFileSync(pj, "utf8")),
      );
  }
  const parent = new Map<string, string | null>();
  const q: string[] = [];
  for (const n of direct)
    if (byName.has(n)) {
      parent.set(n, null);
      q.push(n);
    }
  while (q.length) {
    const n = q.shift()!;
    for (const dep of Object.keys(byName.get(n)?.dependencies ?? {}))
      if (byName.has(dep) && !parent.has(dep)) {
        parent.set(dep, n);
        q.push(dep);
      }
  }
  const via = (n: string) => {
    const chain: string[] = [];
    for (let c: string | null = n; c; c = parent.get(c) ?? null)
      chain.unshift(c);
    return chain.length ? `package.json → ${chain.join(" → ")}` : "（间接）";
  };
  const entries: Entry[] = [];
  for (const d of [...dirs].sort()) {
    const pj = join(d, "package.json");
    if (!existsSync(pj)) continue;
    const p = JSON.parse(readFileSync(pj, "utf8")) as NpmPkg;
    const author =
      typeof p.author === "string" ? stripEmail(p.author) : p.author?.name;
    entries.push({
      name: p.name,
      version: p.version,
      license: npmLicense(p),
      repo: npmRepo(p),
      where: [direct.has(p.name) ? "直接依赖" : "间接依赖"],
      dir: d,
      authors: author ? [author.replace(/\s*\(.*\)$/, "")] : [],
      via: via(p.name),
      deep: false,
    });
  }
  return { entries, viteVersion };
}

// ---------------------------------------------------------------- 输出

function banner(title: string, lines: string[]): string {
  return [
    `# ${title}`,
    "",
    "> 这个文件由 `scripts/spext/third-party-licenses.ts` 生成，不要手改；重新生成：`bun scripts/spext/third-party-licenses.ts`。",
    "> 总的说明、上游代码、随包的原生组件和模型的许可证见仓库根目录的 [THIRD_PARTY_NOTICES.md](https://github.com/aaronpeng2020/spext/blob/main/THIRD_PARTY_NOTICES.md)。",
    "",
    ...lines,
    "",
  ].join("\n");
}

function rustDoc(r: RustInfo): { md: string; shipped: Entry[]; attn: Entry[] } {
  const shipped = [...r.shipped.values()];
  const c = collectTexts(shipped, (e, f) => relative(e.dir, f));
  const build = [...r.buildOnly.values()].sort((a, b) =>
    a.name.localeCompare(b.name),
  );
  const attn = attention(shipped);
  const md = [
    banner("Rust 依赖的许可证", [
      "范围【实测，`cargo metadata --frozen` + `cargo tree --frozen`】：",
      "",
      `- 桌面端：\`src-tauri\`（Cargo.lock sha256 前 12 位 \`${r.lockSha["src-tauri"]}\`），目标 \`aarch64-apple-darwin\`（macOS）、\`x86_64-pc-windows-msvc\`（Windows）；` +
        "crates/spext-core、spext-llm、spext-sync、spext-assist-win 是它的路径依赖，按这个锁文件里的版本编进去，它们自己目录下的 Cargo.lock 只给单独跑测试用。",
      `- iOS：\`crates/spext-ffi\`（Cargo.lock \`${r.lockSha["crates/spext-ffi"]}\`），目标 \`aarch64-apple-ios\`，不含只在生成绑定时用的 \`bindgen\` 特性。`,
      "- 列的是 `cargo tree -e normal` 里的包（正式依赖，含过程宏）；dev-dependencies 不算；build-dependencies 单列在最后，不附全文。",
      "- 「用在」一栏标「（编译期）」的，是过程宏或只被过程宏用到的包（`cargo tree -e normal,no-proc-macro` 里没有）：编译时运行，不链接进程序；保守起见照样附全文。",
      "- 仓库自己的 crate（handy、spext-*，MIT）不列。",
      "",
      `合计 ${shipped.length} 个包，其中链接进程序的：macOS ${shipped.filter((e) => e.where.includes("macOS")).length}、Windows ${shipped.filter((e) => e.where.includes("Windows")).length}、iOS ${shipped.filter((e) => e.where.includes("iOS")).length}；` +
        `${c.groups.size} 份不同的许可证正文，${c.notices.length} 份 NOTICE / 第三方声明。`,
      "",
      "## 需要留意的（不是宽松许可证，或没写许可证）",
      "",
      attentionTable(attn),
      "## 按许可证分组的清单",
      "",
      packageTables(shipped, "用在"),
      textsSection(c),
      "## 只在编译时用的（build-dependencies 及其依赖，以及 `cargo tree -e normal` 里没有、只是 `cargo metadata` 特性并集带出来的包；都不进发布包）",
      "",
      "| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |",
      "| --- | --- | --- | --- | --- |",
      ...build.map(
        (e) =>
          `| ${esc(e.name)} | ${esc(e.version)} | ${esc(e.license || "—")} | ${esc(e.where.join("、"))} | <${e.repo}> |`,
      ),
    ]),
  ].join("\n");
  return { md, shipped, attn };
}

function frontendDoc(f: { entries: Entry[]; viteVersion: string }): {
  md: string;
  attn: Entry[];
} {
  const c = collectTexts(f.entries, (e, file) => relative(e.dir, file));
  const attn = attention(f.entries);
  const md = banner("前端依赖的许可证", [
    `范围【实测】：用 node_modules 里的 vite ${f.viteVersion} 把前端构建到临时目录（带 sourcemap），sourcemap 里出现的 npm 包就是打进前端包的；` +
      "另外加上 tailwindcss（生成的 CSS 里有它的 preflight，sourcemap 记不到）。devDependencies、只在类型里用到的包不在里面。",
    "",
    `合计 ${f.entries.length} 个包（直接依赖 ${f.entries.filter((e) => e.where.includes("直接依赖")).length} 个），${c.groups.size} 份不同的许可证正文。`,
    "",
    "## 需要留意的（不是宽松许可证，或没写许可证）",
    "",
    attentionTable(attn),
    "## 按许可证分组的清单",
    "",
    packageTables(f.entries, "依赖"),
    textsSection(c),
  ]);
  return { md, attn };
}

function countBy(entries: Entry[]): [string, number][] {
  const m = new Map<string, number>();
  for (const e of entries) {
    const k = e.license ? normalizeExpr(e.license) : "（没写许可证）";
    m.set(k, (m.get(k) ?? 0) + 1);
  }
  return [...m.entries()].sort(
    (a, b) => b[1] - a[1] || a[0].localeCompare(b[0]),
  );
}

const isLinked = (e: Entry) => e.where.some((w) => !w.endsWith("（编译期）"));

function summaryBlock(
  rust: Entry[],
  rustAttn: Entry[],
  fe: Entry[],
  feAttn: Entry[],
  buildCount: number,
): string {
  const top = (list: [string, number][], n = 8) => {
    const head = list.slice(0, n).map(([k, v]) => `${k}（${v}）`);
    const rest = list.slice(n).reduce((s, [, v]) => s + v, 0);
    return (
      head.join("、") + (rest ? `、其他 ${list.length - n} 种（${rest}）` : "")
    );
  };
  // 同一个仓库、同一种许可证的合成一项（symphonia 一家就有十几个 crate）
  const names = (l: Entry[]) => {
    const m = new Map<string, Entry[]>();
    for (const e of l) {
      const k = `${e.repo}\u0000${e.license}\u0000${isLinked(e)}`;
      m.set(k, [...(m.get(k) ?? []), e]);
    }
    const parts = [...m.values()].map((g) => {
      const e = g.sort((a, b) => a.name.length - b.name.length)[0];
      const n = g.length > 1 ? ` 等 ${g.length} 个` : "";
      const when = isLinked(e)
        ? e.where.filter((w) => !w.endsWith("（编译期）")).join("、")
        : "只在编译期";
      return `${e.name}${n}（${e.license || "没写"}，${when}）`;
    });
    return parts.length ? parts.join("、") : "没有";
  };
  return [
    "| 部分 | 包数 | 主要许可证（包数） | 清单和全文 |",
    "| --- | ---: | --- | --- |",
    `| Rust 依赖（桌面端 macOS / Windows + iOS） | ${rust.length} | ${esc(top(countBy(rust)))} | [docs/licenses/rust.md](${GH}/docs/licenses/rust.md) |`,
    `| 前端 npm 包（打进前端包的） | ${fe.length} | ${esc(top(countBy(fe)))} | [docs/licenses/frontend.md](${GH}/docs/licenses/frontend.md) |`,
    "",
    "不是宽松许可证（MIT / Apache / BSD / ISC 这类）的依赖：",
    "",
    `- Rust：${names(rustAttn)}`,
    `- 前端：${names(feAttn)}`,
    "",
    `另有 ${buildCount} 个只在编译时用的 Rust 包（build-dependencies 等），不进发布包，列在 rust.md 最后。`,
  ].join("\n");
}

function prettier(text: string, path: string): string {
  const r = spawnSync(
    join(ROOT, "node_modules/.bin/prettier"),
    ["--stdin-filepath", path],
    {
      cwd: ROOT,
      input: text,
      encoding: "utf8",
    },
  );
  if (r.status !== 0) throw new Error(`prettier 失败：${r.stderr}`);
  return r.stdout;
}

// ---------------------------------------------------------------- 原生组件、字体、上游代码

/** 文件里从 start 那行到 end 那行（含）；找不到返回 null。 */
function excerpt(path: string, start: RegExp, end: RegExp): string | null {
  if (!existsSync(path)) return null;
  const lines = readFileSync(path, "utf8").split("\n");
  const i = lines.findIndex((l) => start.test(l));
  if (i < 0) return null;
  let j = i;
  while (j < lines.length - 1 && !end.test(lines[j])) j++;
  return lines
    .slice(i, j + 1)
    .map((l) => l.replace(/^\s{0,3}/, ""))
    .join("\n")
    .trimEnd();
}

function readOr(path: string): string | null {
  return existsSync(path) ? readFileSync(path, "utf8").trimEnd() : null;
}

function llamaTag(): string {
  const sh = readFileSync(
    join(ROOT, "crates/spext-llm/build-llama-server.sh"),
    "utf8",
  );
  const m = sh.match(/^LLAMA_TAG=(\S+)/m);
  if (!m) throw new Error("build-llama-server.sh 里找不到 LLAMA_TAG");
  return m[1];
}

function registryDir(name: string): string | null {
  const base = join(
    process.env.CARGO_HOME ?? join(process.env.HOME ?? "", ".cargo"),
    "registry/src",
  );
  if (!existsSync(base)) return null;
  for (const idx of readdirSync(base)) {
    const d = join(base, idx, name);
    if (existsSync(d)) return d;
  }
  return null;
}

/**
 * docs/licenses/native.md：随应用分发、但不是 Rust crate / npm 包的东西的许可证全文。
 * llama.cpp 的源码取自 build-llama-server.sh 的缓存目录（没有就返回 null，不改 native.md）。
 */
function nativeDoc(): string | null {
  const tag = llamaTag();
  const work =
    process.env.SPEXT_LLM_WORK ??
    join(
      process.env.XDG_CACHE_HOME ?? join(process.env.HOME ?? "", ".cache"),
      "spext-llm-build",
    );
  const L = join(work, `llama.cpp-${tag}`);
  if (!existsSync(join(L, "LICENSE"))) {
    console.warn(
      `警告：找不到 llama.cpp ${tag} 的源码（${L}），docs/licenses/native.md 不更新；先跑一次 crates/spext-llm/build-llama-server.sh`,
    );
    return null;
  }
  const tc = registryDir("transcribe-cpp-sys-0.4.2");
  const sections: [string, string, string | null][] = [
    // [标题, 说明, 正文]
    [
      "Handy",
      "桌面端的上游（https://github.com/cjpais/Handy），本仓库的 LICENSE 保留了它的版权行。",
      readOr(join(ROOT, "LICENSE")),
    ],
    [
      "hex（iOS 听写底层）",
      "https://github.com/anomalyco/hex 的 `ios/`，提交 d482f61f3dc6d17c8294c8a0b961b6ca48c0b66a；原文在 ios/LICENSE-hex。",
      readOr(join(ROOT, "ios/LICENSE-hex")),
    ],
    [
      `llama.cpp ${tag}（llama-server，含 ggml）`,
      `https://github.com/ggml-org/llama.cpp/tree/${tag}；随桌面端分发的 llama-server 静态链接了它，构建脚本会把这份 LICENSE 复制成 resources/spext-llm/LICENSE-llama.cpp.txt。`,
      readOr(join(L, "LICENSE")),
    ],
    [
      "llama.cpp 自带：cpp-httplib",
      "vendor/cpp-httplib（llama-server 的 HTTP 服务）",
      readOr(join(L, "vendor/cpp-httplib/LICENSE")),
    ],
    [
      "llama.cpp 自带：nlohmann/json",
      "vendor/nlohmann（licenses/LICENSE-jsonhpp）",
      readOr(join(L, "licenses/LICENSE-jsonhpp")),
    ],
    [
      "llama.cpp 自带：miniaudio",
      "vendor/miniaudio（mtmd 读音频；公有领域或 MIT No Attribution 二选一）",
      excerpt(
        join(L, "vendor/miniaudio/miniaudio.h"),
        /This software is available as a choice of the following licenses/,
        /^\s*\*\/\s*$/,
      ),
    ],
    [
      "llama.cpp 自带：stb_image",
      "vendor/stb（mtmd 读图片；MIT 或公有领域二选一）",
      excerpt(
        join(L, "vendor/stb/stb_image.h"),
        /This software is available under 2 licenses/,
        /^\s*\*\/\s*$/,
      ),
    ],
    [
      "llama.cpp 自带：subprocess.h",
      "vendor/sheredom（mtmd 的视频辅助，默认编进去；Unlicense）",
      excerpt(
        join(L, "vendor/sheredom/subprocess.h"),
        /This is free and unencumbered software/,
        /unlicense\.org/,
      ),
    ],
    [
      "llama.cpp 自带：xxHash",
      "vendor/hash/xxhash（BSD-2-Clause）",
      readOr(join(L, "vendor/hash/xxhash/LICENSE")),
    ],
    [
      "llama.cpp 自带：rotate-bits",
      "vendor/hash/rotate-bits（MIT）",
      readOr(join(L, "vendor/hash/rotate-bits/LICENSE.md")),
    ],
    [
      "llama.cpp 自带：SHA-256",
      "vendor/hash/sha256（公有领域）",
      readOr(join(L, "vendor/hash/sha256/LICENSE")),
    ],
    [
      "llama.cpp 自带：SHA-1",
      "vendor/hash/sha1（公有领域）",
      excerpt(
        join(L, "vendor/hash/sha1/sha1.c"),
        /SHA-1 in C/,
        /Public Domain/,
      ),
    ],
    [
      "transcribe.cpp（含 ggml、miniz、Silero VAD 的代码）",
      "桌面端经 crates.io 的 transcribe-cpp 0.4.2 / transcribe-cpp-sys 0.4.2 编进程序（这几份也在 rust.md 里）；" +
        "iOS 的 CTranscribe.xcframework 由 ios/scripts/build-asr.sh 从 https://github.com/handy-computer/transcribe.cpp 的提交 275cd50d2c4104c204009a197ac091b9687668e5 编出，同一份源码。",
      tc
        ? [
            readOr(join(tc, "LICENSE")),
            "---- ggml ----",
            readOr(join(tc, "ggml/LICENSE")),
            "---- miniz ----",
            readOr(join(tc, "src/third_party/miniz/LICENSE")),
            "---- Silero VAD ----",
            readOr(join(tc, "src/third_party/silero_vad/LICENSE")),
          ]
            .filter(Boolean)
            .join("\n\n")
        : null,
    ],
    [
      "Silero VAD v6.2 模型（silero-vad-v6.2-F32.gguf）",
      "src-tauri/resources/models/ 和 iOS 应用里随包分发；https://huggingface.co/handy-computer/silero-vad-v6.2-gguf 从 https://github.com/snakers4/silero-vad 转换而来。",
      tc ? readOr(join(tc, "src/third_party/silero_vad/LICENSE")) : null,
    ],
    [
      "jieba 词典（crates/spext-core/data/jieba-dict-f5.txt）",
      "jieba-rs 0.11.0 的 src/data/dict.txt（即 https://github.com/fxsjy/jieba 的词典），只留词频 ≥ 5 的词；说明见 crates/spext-core/data/README.md。",
      excerpt(
        join(ROOT, "crates/spext-core/data/README.md"),
        /^The MIT License/,
        /CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE\./,
      ),
    ],
    [
      "Noto Sans CJK SC（src/assets/fonts/cjk-subset.woff2 的来源）",
      "scripts/build-cjk-font.ts 从 https://github.com/notofonts/noto-cjk 的 Sans2.004 NotoSansCJKsc-VF.otf 裁出子集。字体 name 表里的版权行：" +
        "© 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'.",
      readOr(join(HERE, "license-texts/OFL-1.1.txt")),
    ],
  ];
  const out: string[] = [];
  for (const [title, note, text] of sections) {
    out.push(`## ${title}`, "", note, "");
    if (text) out.push(fence(text), "");
    else {
      console.warn(`警告：native.md 的「${title}」找不到许可证原文`);
      out.push("（本机找不到原文，重新生成前先准备好源码）", "");
    }
  }
  return banner("随应用分发的原生组件、模型和字体的许可证", [
    "llama.cpp 和它自带的库从 `crates/spext-llm/build-llama-server.sh` 下载的源码里摘出【实测】；transcribe.cpp 的几份从 crates.io 的 transcribe-cpp-sys 0.4.2 里摘出【实测】。",
    "",
    ...out,
  ]);
}

function main() {
  const rust = collectRust();
  const fe = collectFrontend();
  const r = rustDoc(rust);
  const f = frontendDoc(fe);

  const outputs: [string, string][] = [
    ["docs/licenses/rust.md", r.md],
    ["docs/licenses/frontend.md", f.md],
  ];
  const native = nativeDoc();
  if (native) outputs.push(["docs/licenses/native.md", native]);

  const noticesPath = join(ROOT, "THIRD_PARTY_NOTICES.md");
  const begin =
    "<!-- BEGIN GENERATED: scripts/spext/third-party-licenses.ts -->";
  const end = "<!-- END GENERATED -->";
  const notices = readFileSync(noticesPath, "utf8");
  const a = notices.indexOf(begin);
  const b = notices.indexOf(end);
  if (a < 0 || b < a)
    throw new Error(`THIRD_PARTY_NOTICES.md 里找不到 ${begin} … ${end}`);
  const block = summaryBlock(
    r.shipped,
    r.attn,
    fe.entries,
    f.attn,
    rust.buildOnly.size,
  );
  const updated = prettier(
    `${notices.slice(0, a + begin.length)}\n\n${block}\n\n${notices.slice(b)}`,
    "THIRD_PARTY_NOTICES.md",
  );
  outputs.push(["THIRD_PARTY_NOTICES.md", updated]);

  let stale = false;
  for (const [rel, content] of outputs) {
    const p = join(ROOT, rel);
    const old = existsSync(p) ? readFileSync(p, "utf8") : "";
    if (old === content) {
      console.log(`不变  ${rel}`);
      continue;
    }
    stale = true;
    if (CHECK) {
      console.log(`过期  ${rel}`);
      continue;
    }
    mkdirSync(dirname(p), { recursive: true });
    writeFileSync(p, content);
    console.log(
      `写入  ${rel}（${(Buffer.byteLength(content) / 1024).toFixed(0)} KB）`,
    );
  }
  console.log(
    `Rust：${r.shipped.length} 个包，非宽松 ${r.attn.length} 个；前端：${fe.entries.length} 个包，非宽松 ${f.attn.length} 个`,
  );
  for (const e of [...r.attn, ...f.attn])
    console.log(
      `  留意：${e.name} ${e.version} ${e.license || "（没写）"} ← ${e.via}`,
    );
  if (CHECK && stale) process.exit(1);
}

main();
