# 前端依赖的许可证

> 这个文件由 `scripts/spext/third-party-licenses.ts` 生成，不要手改；重新生成：`bun scripts/spext/third-party-licenses.ts`。
> 总的说明、上游代码、随包的原生组件和模型的许可证见仓库根目录的 [THIRD_PARTY_NOTICES.md](https://github.com/aaronpeng2020/spext/blob/main/THIRD_PARTY_NOTICES.md)。

范围【实测】：用 node_modules 里的 vite 6.4.1 把前端构建到临时目录（带 sourcemap），sourcemap 里出现的 npm 包就是打进前端包的；另外加上 tailwindcss（生成的 CSS 里有它的 preflight，sourcemap 记不到）。devDependencies、只在类型里用到的包不在里面。

合计 115 个包（直接依赖 26 个），5 份不同的许可证正文。

## 需要留意的（不是宽松许可证，或没写许可证）

（没有）

## 按许可证分组的清单

| 许可证 | 包数 |
| --- | ---: |
| [MIT](#mit) | 99 |
| [MIT OR Apache-2.0](#mit-or-apache-20) | 13 |
| [ISC](#isc) | 2 |
| [BSD-3-Clause](#bsd-3-clause) | 1 |

### MIT

| 包 | 版本 | 许可证表达式 | 依赖 | 仓库 |
| --- | --- | --- | --- | --- |
| @babel/runtime | 7.28.4 | MIT | 间接依赖 | <https://github.com/babel/babel> |
| @emotion/cache | 11.14.0 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/cache> |
| @emotion/hash | 0.9.2 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/hash> |
| @emotion/memoize | 0.9.0 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/memoize> |
| @emotion/react | 11.14.0 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/react> |
| @emotion/serialize | 1.3.3 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/serialize> |
| @emotion/sheet | 1.4.0 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/sheet> |
| @emotion/unitless | 0.10.0 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/unitless> |
| @emotion/use-insertion-effect-with-fallbacks | 1.2.0 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/use-insertion-effect-with-fallbacks> |
| @emotion/utils | 1.4.2 | MIT | 间接依赖 | <https://github.com/emotion-js/emotion/tree/main/packages/utils> |
| @floating-ui/dom | 1.7.4 | MIT | 间接依赖 | <https://github.com/floating-ui/floating-ui> |
| @floating-ui/utils | 0.2.10 | MIT | 间接依赖 | <https://github.com/floating-ui/floating-ui> |
| @handy-computer/models | 0.2.3 | MIT | 直接依赖 | <https://github.com/handy-computer/models> |
| bail | 2.0.2 | MIT | 间接依赖 | <https://github.com/wooorm/bail> |
| ccount | 2.0.1 | MIT | 间接依赖 | <https://github.com/wooorm/ccount> |
| comma-separated-tokens | 2.0.3 | MIT | 间接依赖 | <https://github.com/wooorm/comma-separated-tokens> |
| decode-named-character-reference | 1.3.0 | MIT | 间接依赖 | <https://github.com/wooorm/decode-named-character-reference> |
| escape-string-regexp | 5.0.0 | MIT | 间接依赖 | <https://github.com/sindresorhus/escape-string-regexp> |
| estree-util-is-identifier-name | 3.0.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/estree-util-is-identifier-name> |
| extend | 3.0.2 | MIT | 间接依赖 | <https://github.com/justmoon/node-extend> |
| hast-util-to-jsx-runtime | 2.3.6 | MIT | 间接依赖 | <https://github.com/syntax-tree/hast-util-to-jsx-runtime> |
| hast-util-whitespace | 3.0.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/hast-util-whitespace> |
| html-parse-stringify | 3.0.1 | MIT | 间接依赖 | <https://github.com/henrikjoreteg/html-parse-stringify> |
| html-url-attributes | 3.0.1 | MIT | 间接依赖 | <https://github.com/rehypejs/rehype-minify/tree/main/packages/html-url-attributes> |
| i18next | 25.7.2 | MIT | 直接依赖 | <https://github.com/i18next/i18next> |
| immer | 11.1.3 | MIT | 直接依赖 | <https://github.com/immerjs/immer> |
| inline-style-parser | 0.2.7 | MIT | 间接依赖 | <https://github.com/remarkablemark/inline-style-parser> |
| is-plain-obj | 4.1.0 | MIT | 间接依赖 | <https://github.com/sindresorhus/is-plain-obj> |
| longest-streak | 3.1.0 | MIT | 间接依赖 | <https://github.com/wooorm/longest-streak> |
| markdown-table | 3.1.0 | MIT | 间接依赖 | <https://github.com/wooorm/markdown-table> |
| mdast-util-find-and-replace | 3.0.5 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-find-and-replace> |
| mdast-util-from-markdown | 2.0.3 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-from-markdown> |
| mdast-util-gfm | 3.1.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-gfm> |
| mdast-util-gfm-autolink-literal | 2.1.2 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-gfm-autolink-literal> |
| mdast-util-gfm-footnote | 2.1.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-gfm-footnote> |
| mdast-util-gfm-strikethrough | 2.0.1 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-gfm-strikethrough> |
| mdast-util-gfm-table | 2.0.1 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-gfm-table> |
| mdast-util-gfm-task-list-item | 2.0.1 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-gfm-task-list-item> |
| mdast-util-phrasing | 4.1.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-phrasing> |
| mdast-util-to-hast | 13.2.1 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-to-hast> |
| mdast-util-to-markdown | 2.1.2 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-to-markdown> |
| mdast-util-to-string | 4.0.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/mdast-util-to-string> |
| memoize-one | 6.0.0 | MIT | 间接依赖 | <https://github.com/alexreardon/memoize-one> |
| micromark | 4.0.2 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark> |
| micromark-core-commonmark | 2.0.3 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-core-commonmark> |
| micromark-extension-gfm | 3.0.0 | MIT | 间接依赖 | <https://github.com/micromark/micromark-extension-gfm> |
| micromark-extension-gfm-autolink-literal | 2.1.0 | MIT | 间接依赖 | <https://github.com/micromark/micromark-extension-gfm-autolink-literal> |
| micromark-extension-gfm-footnote | 2.1.0 | MIT | 间接依赖 | <https://github.com/micromark/micromark-extension-gfm-footnote> |
| micromark-extension-gfm-strikethrough | 2.1.0 | MIT | 间接依赖 | <https://github.com/micromark/micromark-extension-gfm-strikethrough> |
| micromark-extension-gfm-table | 2.1.2 | MIT | 间接依赖 | <https://github.com/micromark/micromark-extension-gfm-table> |
| micromark-extension-gfm-task-list-item | 2.1.0 | MIT | 间接依赖 | <https://github.com/micromark/micromark-extension-gfm-task-list-item> |
| micromark-factory-destination | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-factory-destination> |
| micromark-factory-label | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-factory-label> |
| micromark-factory-space | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-factory-space> |
| micromark-factory-title | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-factory-title> |
| micromark-factory-whitespace | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-factory-whitespace> |
| micromark-util-character | 2.1.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-character> |
| micromark-util-chunked | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-chunked> |
| micromark-util-classify-character | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-classify-character> |
| micromark-util-combine-extensions | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-combine-extensions> |
| micromark-util-decode-numeric-character-reference | 2.0.2 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-decode-numeric-character-reference> |
| micromark-util-decode-string | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-decode-string> |
| micromark-util-html-tag-name | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-html-tag-name> |
| micromark-util-normalize-identifier | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-normalize-identifier> |
| micromark-util-resolve-all | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-resolve-all> |
| micromark-util-sanitize-uri | 2.0.1 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-sanitize-uri> |
| micromark-util-subtokenize | 2.1.0 | MIT | 间接依赖 | <https://github.com/micromark/micromark/tree/main/packages/micromark-util-subtokenize> |
| property-information | 7.2.0 | MIT | 间接依赖 | <https://github.com/wooorm/property-information> |
| react | 18.3.1 | MIT | 直接依赖 | <https://github.com/facebook/react> |
| react-dom | 18.3.1 | MIT | 直接依赖 | <https://github.com/facebook/react> |
| react-i18next | 16.4.1 | MIT | 直接依赖 | <https://github.com/i18next/react-i18next> |
| react-is | 16.13.1 | MIT | 间接依赖 | <https://github.com/facebook/react> |
| react-markdown | 10.1.0 | MIT | 直接依赖 | <https://github.com/remarkjs/react-markdown> |
| react-select | 5.10.2 | MIT | 直接依赖 | <https://github.com/JedWatson/react-select/tree/master/packages/react-select> |
| remark-gfm | 4.0.1 | MIT | 直接依赖 | <https://github.com/remarkjs/remark-gfm> |
| remark-parse | 11.0.0 | MIT | 间接依赖 | <https://github.com/remarkjs/remark/tree/main/packages/remark-parse> |
| remark-rehype | 11.1.2 | MIT | 间接依赖 | <https://github.com/remarkjs/remark-rehype> |
| scheduler | 0.23.2 | MIT | 间接依赖 | <https://github.com/facebook/react> |
| space-separated-tokens | 2.0.2 | MIT | 间接依赖 | <https://github.com/wooorm/space-separated-tokens> |
| style-to-js | 1.1.21 | MIT | 间接依赖 | <https://github.com/remarkablemark/style-to-js> |
| style-to-object | 1.0.14 | MIT | 间接依赖 | <https://github.com/remarkablemark/style-to-object> |
| stylis | 4.2.0 | MIT | 间接依赖 | <https://github.com/thysultan/stylis.js> |
| tailwindcss | 4.1.16 | MIT | 直接依赖 | <https://github.com/tailwindlabs/tailwindcss> |
| tauri-plugin-macos-permissions-api | 2.3.0 | MIT | 直接依赖 | <https://github.com/ayangweb/tauri-plugin-macos-permissions> |
| trim-lines | 3.0.1 | MIT | 间接依赖 | <https://github.com/wooorm/trim-lines> |
| trough | 2.2.0 | MIT | 间接依赖 | <https://github.com/wooorm/trough> |
| unified | 11.0.5 | MIT | 间接依赖 | <https://github.com/unifiedjs/unified> |
| unist-util-is | 6.0.1 | MIT | 间接依赖 | <https://github.com/syntax-tree/unist-util-is> |
| unist-util-position | 5.0.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/unist-util-position> |
| unist-util-stringify-position | 4.0.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/unist-util-stringify-position> |
| unist-util-visit | 5.1.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/unist-util-visit> |
| unist-util-visit-parents | 6.0.2 | MIT | 间接依赖 | <https://github.com/syntax-tree/unist-util-visit-parents> |
| unist-util-visit-parents | 6.1.0 | MIT | 间接依赖 | <https://github.com/syntax-tree/unist-util-visit-parents> |
| use-isomorphic-layout-effect | 1.2.1 | MIT | 间接依赖 | <https://github.com/Andarist/use-isomorphic-layout-effect> |
| use-sync-external-store | 1.6.0 | MIT | 间接依赖 | <https://github.com/facebook/react> |
| vfile | 6.0.3 | MIT | 间接依赖 | <https://github.com/vfile/vfile> |
| vfile-message | 4.0.3 | MIT | 间接依赖 | <https://github.com/vfile/vfile-message> |
| void-elements | 3.1.0 | MIT | 间接依赖 | <https://github.com/pugjs/void-elements> |
| zustand | 5.0.8 | MIT | 直接依赖 | <https://github.com/pmndrs/zustand> |

### MIT OR Apache-2.0

| 包 | 版本 | 许可证表达式 | 依赖 | 仓库 |
| --- | --- | --- | --- | --- |
| @tauri-apps/api | 2.10.1 | Apache-2.0 OR MIT | 直接依赖 | <https://github.com/tauri-apps/tauri> |
| @tauri-apps/api | 2.11.1 | Apache-2.0 OR MIT | 直接依赖 | <https://github.com/tauri-apps/tauri> |
| @tauri-apps/api | 2.9.0 | Apache-2.0 OR MIT | 直接依赖 | <https://github.com/tauri-apps/tauri> |
| @tauri-apps/api | 2.9.0 | Apache-2.0 OR MIT | 直接依赖 | <https://github.com/tauri-apps/tauri> |
| @tauri-apps/api | 2.9.0 | Apache-2.0 OR MIT | 直接依赖 | <https://github.com/tauri-apps/tauri> |
| @tauri-apps/api | 2.9.0 | Apache-2.0 OR MIT | 直接依赖 | <https://github.com/tauri-apps/tauri> |
| @tauri-apps/api | 2.9.0 | Apache-2.0 OR MIT | 直接依赖 | <https://github.com/tauri-apps/tauri> |
| @tauri-apps/plugin-dialog | 2.6.0 | MIT OR Apache-2.0 | 直接依赖 | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-fs | 2.4.4 | MIT OR Apache-2.0 | 直接依赖 | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-opener | 2.5.2 | MIT OR Apache-2.0 | 直接依赖 | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-os | 2.3.2 | MIT OR Apache-2.0 | 直接依赖 | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-process | 2.3.1 | MIT OR Apache-2.0 | 直接依赖 | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-updater | 2.10.1 | MIT OR Apache-2.0 | 直接依赖 | <https://github.com/tauri-apps/plugins-workspace> |

### ISC

| 包 | 版本 | 许可证表达式 | 依赖 | 仓库 |
| --- | --- | --- | --- | --- |
| @ungap/structured-clone | 1.3.2 | ISC | 间接依赖 | <https://github.com/ungap/structured-clone> |
| lucide-react | 0.542.0 | ISC | 直接依赖 | <https://github.com/lucide-icons/lucide> |

### BSD-3-Clause

| 包 | 版本 | 许可证表达式 | 依赖 | 仓库 |
| --- | --- | --- | --- | --- |
| hoist-non-react-statics | 3.3.2 | BSD-3-Clause | 间接依赖 | <https://github.com/mridgway/hoist-non-react-statics> |

## 许可证全文

同一份正文只放一次；正文上面逐包列出它们自己的版权行（从各包的许可证文件里原样摘出，没有版权行的包只列包名）。

### 1. BSD-3-Clause（1 个包）

- hoist-non-react-statics 3.3.2：Copyright (c) 2015, Yahoo! Inc. All rights reserved.

~~~text
Software License Agreement (BSD License)
========================================

----------------------------------------------------

Redistribution and use of this software in source and binary forms, with or
without modification, are permitted provided that the following conditions are
met:

  * Redistributions of source code must retain the above copyright notice, this
    list of conditions and the following disclaimer.
  * Redistributions in binary form must reproduce the above copyright notice,
    this list of conditions and the following disclaimer in the documentation
    and/or other materials provided with the distribution.
  * Neither the name of Yahoo! Inc. nor the names of YUI's contributors may be
    used to endorse or promote products derived from this software without
    specific prior written permission of Yahoo! Inc.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
~~~

### 2. ISC（1 个包）

- @ungap/structured-clone 1.3.2：Copyright (c) 2021, Andrea Giammarchi, @WebReflection

~~~text
ISC License


Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH
REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY
AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT,
INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM
LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE
OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR
PERFORMANCE OF THIS SOFTWARE.
~~~

### 3. MIT（64 个包）

- bail 2.0.2：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- ccount 2.0.1：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- comma-separated-tokens 2.0.3：Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>
- decode-named-character-reference 1.3.0：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- estree-util-is-identifier-name 3.0.0：Copyright (c) 2020 Titus Wormer <tituswormer@gmail.com>
- hast-util-to-jsx-runtime 2.3.6：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- hast-util-whitespace 3.0.0：Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>
- html-url-attributes 3.0.1：Copyright (c) Titus Wormer
- inline-style-parser 0.2.7：Copyright (c) 2012 TJ Holowaychuk <tj@vision-media.ca>
- longest-streak 3.1.0：Copyright (c) 2015 Titus Wormer <mailto:tituswormer@gmail.com>
- markdown-table 3.1.0：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-find-and-replace 3.0.5：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-from-markdown 2.0.3：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-gfm 3.1.0：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-gfm-autolink-literal 2.1.2：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-gfm-footnote 2.1.0：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-gfm-strikethrough 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-gfm-table 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-gfm-task-list-item 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-phrasing 4.1.0：Copyright (c) 2017 Titus Wormer <tituswormer@gmail.com>；Copyright (c) 2017 Victor Felder <victor@draft.li>
- mdast-util-to-hast 13.2.1：Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>
- mdast-util-to-markdown 2.1.2：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- mdast-util-to-string 4.0.0：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- micromark 4.0.2：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-core-commonmark 2.0.3：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-extension-gfm 3.0.0：Copyright (c) 2020 Titus Wormer <tituswormer@gmail.com>
- micromark-extension-gfm-autolink-literal 2.1.0：Copyright (c) 2020 Titus Wormer <tituswormer@gmail.com>
- micromark-extension-gfm-footnote 2.1.0：Copyright (c) 2021 Titus Wormer <tituswormer@gmail.com>
- micromark-extension-gfm-strikethrough 2.1.0：Copyright (c) 2020 Titus Wormer <tituswormer@gmail.com>
- micromark-extension-gfm-table 2.1.2：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-extension-gfm-task-list-item 2.1.0：Copyright (c) 2020 Titus Wormer <tituswormer@gmail.com>
- micromark-factory-destination 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-factory-label 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-factory-space 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-factory-title 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-factory-whitespace 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-character 2.1.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-chunked 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-classify-character 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-combine-extensions 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-decode-numeric-character-reference 2.0.2：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-decode-string 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-html-tag-name 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-normalize-identifier 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-resolve-all 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-sanitize-uri 2.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- micromark-util-subtokenize 2.1.0：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- property-information 7.2.0：Copyright (c) Titus Wormer <mailto:tituswormer@gmail.com>
- remark-gfm 4.0.1：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- remark-parse 11.0.0：Copyright (c) 2014 Titus Wormer <tituswormer@gmail.com>
- remark-rehype 11.1.2：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- space-separated-tokens 2.0.2：Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>
- trim-lines 3.0.1：Copyright (c) 2015 Titus Wormer <mailto:tituswormer@gmail.com>
- trough 2.2.0：Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>
- unified 11.0.5：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- unist-util-is 6.0.1：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- unist-util-position 5.0.0：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- unist-util-stringify-position 4.0.0：Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>
- unist-util-visit 5.1.0：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- unist-util-visit-parents 6.0.2：Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>
- unist-util-visit-parents 6.1.0：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- vfile 6.0.3：Copyright (c) 2015 Titus Wormer <tituswormer@gmail.com>
- vfile-message 4.0.3：Copyright (c) Titus Wormer <tituswormer@gmail.com>
- void-elements 3.1.0：Copyright (c) 2014 hemanth

~~~text
(The MIT License)


Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
'Software'), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
~~~

### 4. MIT（40 个包）

- @babel/runtime 7.28.4：Copyright (c) 2014-present Sebastian McKenzie and other contributors
- @emotion/cache 11.14.0：Copyright (c) Emotion team and other contributors
- @emotion/hash 0.9.2：Copyright (c) Emotion team and other contributors
- @emotion/memoize 0.9.0：Copyright (c) Emotion team and other contributors
- @emotion/react 11.14.0：Copyright (c) Emotion team and other contributors
- @emotion/serialize 1.3.3：Copyright (c) Emotion team and other contributors
- @emotion/sheet 1.4.0：Copyright (c) Emotion team and other contributors
- @emotion/unitless 0.10.0：Copyright (c) Emotion team and other contributors
- @emotion/use-insertion-effect-with-fallbacks 1.2.0：Copyright (c) Emotion team and other contributors
- @emotion/utils 1.4.2：Copyright (c) Emotion team and other contributors
- @floating-ui/dom 1.7.4：Copyright (c) 2021-present Floating UI contributors
- @floating-ui/utils 0.2.10：Copyright (c) 2021-present Floating UI contributors
- @tauri-apps/api 2.10.1：Copyright (c) 2017 - Present Tauri Apps Contributors
- @tauri-apps/api 2.11.1：Copyright (c) 2017 - Present Tauri Apps Contributors
- @tauri-apps/api 2.9.0：Copyright (c) 2017 - Present Tauri Apps Contributors
- @tauri-apps/api 2.9.0：Copyright (c) 2017 - Present Tauri Apps Contributors
- @tauri-apps/api 2.9.0：Copyright (c) 2017 - Present Tauri Apps Contributors
- @tauri-apps/api 2.9.0：Copyright (c) 2017 - Present Tauri Apps Contributors
- @tauri-apps/api 2.9.0：Copyright (c) 2017 - Present Tauri Apps Contributors
- escape-string-regexp 5.0.0：Copyright (c) Sindre Sorhus <sindresorhus@gmail.com> (https://sindresorhus.com)
- extend 3.0.2：Copyright (c) 2014 Stefan Thomas
- i18next 25.7.2：Copyright (c) 2025 i18next
- immer 11.1.3：Copyright (c) 2017 Michel Weststrate
- is-plain-obj 4.1.0：Copyright (c) Sindre Sorhus <sindresorhus@gmail.com> (https://sindresorhus.com)
- memoize-one 6.0.0：Copyright (c) 2019 Alexander Reardon
- react 18.3.1：Copyright (c) Facebook, Inc. and its affiliates.
- react-dom 18.3.1：Copyright (c) Facebook, Inc. and its affiliates.
- react-i18next 16.4.1：Copyright (c) 2025 i18next
- react-is 16.13.1：Copyright (c) Facebook, Inc. and its affiliates.
- react-markdown 10.1.0：Copyright (c) Espen Hovlandsdal
- react-select 5.10.2：Copyright (c) 2022 Jed Watson
- scheduler 0.23.2：Copyright (c) Facebook, Inc. and its affiliates.
- style-to-js 1.1.21：Copyright (c) 2020 Menglin "Mark" Xu <mark@remarkablemark.org>
- style-to-object 1.0.14：Copyright (c) 2017 Menglin "Mark" Xu <mark@remarkablemark.org>
- stylis 4.2.0：Copyright (c) 2016-present Sultan Tarimo
- tailwindcss 4.1.16：Copyright (c) Tailwind Labs, Inc.
- tauri-plugin-macos-permissions-api 2.3.0：Copyright (c) 2024 ayang
- use-isomorphic-layout-effect 1.2.1：Copyright (c) Mateusz Burzyński
- use-sync-external-store 1.6.0：Copyright (c) Meta Platforms, Inc. and affiliates.
- zustand 5.0.8：Copyright (c) 2019 Paul Henschel

~~~text
MIT License


Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
~~~

### 5. MIT + ISC（1 个包）

- lucide-react 0.542.0：Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2023 as part of Feather (MIT). All other copyright (c) for Lucide are held by Lucide Contributors 2025.；Copyright (c) 2013-2023 Cole Bemis

~~~text
ISC License


Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

---

The MIT License (MIT) (for portions derived from Feather)


Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
~~~

## NOTICE 和第三方声明文件

下面这些文件按原样附上（Apache-2.0 要求随附 NOTICE）。

### @tauri-apps/plugin-dialog 2.6.0：LICENSE.spdx

~~~text
SPDXVersion: SPDX-2.1
DataLicense: CC0-1.0
PackageName: tauri
DataFormat: SPDXRef-1
PackageSupplier: Organization: The Tauri Programme in the Commons Conservancy
PackageHomePage: https://tauri.app
PackageLicenseDeclared: Apache-2.0
PackageLicenseDeclared: MIT
PackageCopyrightText: 2019-2022, The Tauri Programme in the Commons Conservancy
PackageSummary: <text>Tauri is a rust project that enables developers to make secure
and small desktop applications using a web frontend.
                </text>
PackageComment: <text>The package includes the following libraries; see
Relationship information.
                </text>
Created: 2019-05-20T09:00:00Z
PackageDownloadLocation: git://github.com/tauri-apps/tauri
PackageDownloadLocation: git+https://github.com/tauri-apps/tauri.git
PackageDownloadLocation: git+ssh://github.com/tauri-apps/tauri.git
Creator: Person: Daniel Thompson-Yvetot
~~~

## 包里没带许可证文件的

这些包的发布包里找不到对应许可证的文件（或者没写许可证），版权行按包的作者字段补；许可证正文见上面同类的全文。

| 包 | 版本 | 许可证表达式 | 缺的文本 | 作者（当版权人） | 仓库 |
| --- | --- | --- | --- | --- | --- |
| @handy-computer/models | 0.2.3 | MIT | MIT | — | <https://github.com/handy-computer/models> |
| @tauri-apps/plugin-dialog | 2.6.0 | MIT OR Apache-2.0 | MIT | — | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-fs | 2.4.4 | MIT OR Apache-2.0 | MIT | — | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-opener | 2.5.2 | MIT OR Apache-2.0 | MIT | — | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-os | 2.3.2 | MIT OR Apache-2.0 | MIT | — | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-process | 2.3.1 | MIT OR Apache-2.0 | MIT | — | <https://github.com/tauri-apps/plugins-workspace> |
| @tauri-apps/plugin-updater | 2.10.1 | MIT OR Apache-2.0 | MIT | — | <https://github.com/tauri-apps/plugins-workspace> |
| html-parse-stringify | 3.0.1 | MIT | MIT | Henrik Joreteg | <https://github.com/henrikjoreteg/html-parse-stringify> |

