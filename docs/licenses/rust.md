# Rust 依赖的许可证

> 这个文件由 `scripts/spext/third-party-licenses.ts` 生成，不要手改；重新生成：`bun scripts/spext/third-party-licenses.ts`。
> 总的说明、上游代码、随包的原生组件和模型的许可证见仓库根目录的 [THIRD_PARTY_NOTICES.md](https://github.com/aaronpeng2020/spext/blob/main/THIRD_PARTY_NOTICES.md)。

范围【实测，`cargo metadata --frozen` + `cargo tree --frozen`】：

- 桌面端：`src-tauri`（Cargo.lock sha256 前 12 位 `87e87621c68a`），目标 `aarch64-apple-darwin`（macOS）、`x86_64-pc-windows-msvc`（Windows）；crates/spext-core、spext-llm、spext-sync、spext-assist-win 是它的路径依赖，按这个锁文件里的版本编进去，它们自己目录下的 Cargo.lock 只给单独跑测试用。
- iOS：`crates/spext-ffi`（Cargo.lock `9ceac48403e3`），目标 `aarch64-apple-ios`，不含只在生成绑定时用的 `bindgen` 特性。
- 列的是 `cargo tree -e normal` 里的包（正式依赖，含过程宏）；dev-dependencies 不算；build-dependencies 单列在最后，不附全文。
- 「用在」一栏标「（编译期）」的，是过程宏或只被过程宏用到的包（`cargo tree -e normal,no-proc-macro` 里没有）：编译时运行，不链接进程序；保守起见照样附全文。
- 仓库自己的 crate（handy、spext-*，MIT）不列。

合计 640 个包，其中链接进程序的：macOS 424、Windows 402、iOS 75；38 份不同的许可证正文，13 份 NOTICE / 第三方声明。

## 需要留意的（不是宽松许可证，或没写许可证）

| 包 | 版本 | 许可证表达式 | 用在 | 被谁引入（一条依赖路径） |
| --- | --- | --- | --- | --- |
| symphonia | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia |
| symphonia-bundle-flac | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-bundle-flac |
| symphonia-bundle-mp3 | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-bundle-mp3 |
| symphonia-codec-aac | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-codec-aac |
| symphonia-codec-adpcm | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-codec-adpcm |
| symphonia-codec-alac | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-codec-alac |
| symphonia-codec-pcm | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-codec-pcm |
| symphonia-codec-vorbis | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-codec-vorbis |
| symphonia-core | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-core |
| symphonia-format-isomp4 | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-format-isomp4 |
| symphonia-format-mkv | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-format-mkv |
| symphonia-format-ogg | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-format-ogg |
| symphonia-format-riff | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-format-riff |
| symphonia-metadata | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-metadata |
| symphonia-utils-xiph | 0.5.5 | MPL-2.0 | macOS、Windows | handy → symphonia → symphonia-bundle-flac → symphonia-utils-xiph |
| option-ext | 0.2.0 | MPL-2.0 | macOS、Windows | handy → hf-hub → dirs → dirs-sys → option-ext |
| cssparser | 0.36.0 | MPL-2.0 | macOS（编译期）、Windows（编译期） | handy → tauri → tauri-utils → dom_query → cssparser |
| selectors | 0.36.1 | MPL-2.0 | macOS（编译期）、Windows（编译期） | handy → tauri → tauri-utils → dom_query → selectors |
| cssparser | 0.29.6 | MPL-2.0 | macOS（编译期）、Windows（编译期） | handy → tauri → tauri-utils → kuchikiki → cssparser |
| selectors | 0.24.0 | MPL-2.0 | macOS（编译期）、Windows（编译期） | handy → tauri → tauri-utils → kuchikiki → selectors |
| cssparser-macros | 0.6.1 | MPL-2.0 | macOS（编译期）、Windows（编译期） | handy → tauri → tauri-utils → dom_query → cssparser → cssparser-macros |
| dtoa-short | 0.3.5 | MPL-2.0 | macOS（编译期）、Windows（编译期） | handy → tauri → tauri-utils → dom_query → cssparser → dtoa-short |
| uniffi | 0.33.0 | MPL-2.0 | iOS | spext-ffi → uniffi |
| uniffi_core | 0.33.0 | MPL-2.0 | iOS | spext-ffi → uniffi → uniffi_core |
| uniffi_macros | 0.33.0 | MPL-2.0 | iOS（编译期） | spext-ffi → uniffi → uniffi_macros |
| uniffi_pipeline | 0.33.0 | MPL-2.0 | iOS | spext-ffi → uniffi → uniffi_pipeline |
| uniffi_internal_macros | 0.33.0 | MPL-2.0 | iOS（编译期） | spext-ffi → uniffi → uniffi_bindgen → uniffi_internal_macros |
| uniffi_meta | 0.33.0 | MPL-2.0 | iOS（编译期） | spext-ffi → uniffi → uniffi_bindgen → uniffi_meta |

## 按许可证分组的清单

| 许可证 | 包数 |
| --- | ---: |
| [MIT OR Apache-2.0](#mit-or-apache-20) | 388 |
| [MIT](#mit) | 124 |
| [MPL-2.0](#mpl-20) | 28 |
| [MIT OR Apache-2.0 OR Zlib](#mit-or-apache-20-or-zlib) | 26 |
| [Unicode-3.0](#unicode-30) | 18 |
| [Apache-2.0](#apache-20) | 12 |
| [MIT OR Unlicense](#mit-or-unlicense) | 10 |
| [BSD-3-Clause](#bsd-3-clause) | 4 |
| [MIT OR Apache-2.0 OR BSD-2-Clause](#mit-or-apache-20-or-bsd-2-clause) | 3 |
| [(MIT OR Apache-2.0) AND Unicode-3.0](#mit-or-apache-20-and-unicode-30) | 2 |
| [Apache-2.0 OR BSD-3-Clause](#apache-20-or-bsd-3-clause) | 2 |
| [BSL-1.0](#bsl-10) | 2 |
| [CDLA-Permissive-2.0](#cdla-permissive-20) | 2 |
| [ISC](#isc) | 2 |
| [MIT OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception](#mit-or-apache-20-or-apache-20-with-llvm-exception) | 2 |
| [MIT OR Apache-2.0 OR ISC](#mit-or-apache-20-or-isc) | 2 |
| [MIT OR BSD-3-Clause](#mit-or-bsd-3-clause) | 2 |
| [Zlib](#zlib) | 2 |
| [(MIT OR Apache-2.0) AND BSD-3-Clause](#mit-or-apache-20-and-bsd-3-clause) | 1 |
| [Apache-2.0 AND ISC](#apache-20-and-isc) | 1 |
| [Apache-2.0 AND MIT](#apache-20-and-mit) | 1 |
| [Apache-2.0 OR 0BSD](#apache-20-or-0bsd) | 1 |
| [Apache-2.0 OR BSL-1.0](#apache-20-or-bsl-10) | 1 |
| [BSD-2-Clause](#bsd-2-clause) | 1 |
| [BSD-3-Clause AND MIT](#bsd-3-clause-and-mit) | 1 |
| [MIT OR Apache-2.0 OR 0BSD](#mit-or-apache-20-or-0bsd) | 1 |
| [MIT-0 OR Apache-2.0 OR CC0-1.0](#mit-0-or-apache-20-or-cc0-10) | 1 |

### MIT OR Apache-2.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| aead | 0.5.2 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/traits> |
| ahash | 0.8.12 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/tkaitchuck/ahash> |
| allocator-api2 | 0.2.21 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/zakarumych/allocator-api2> |
| anstream | 0.6.21 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-cli/anstyle> |
| anstyle | 1.0.14 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-cli/anstyle> |
| anstyle-parse | 0.2.7 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-cli/anstyle> |
| anstyle-query | 1.1.5 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-cli/anstyle> |
| anstyle-wincon | 3.0.11 | MIT OR Apache-2.0 | Windows | <https://github.com/rust-cli/anstyle> |
| anyhow | 1.0.102 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/anyhow> |
| anyhow | 1.0.105 | MIT OR Apache-2.0 | iOS | <https://github.com/dtolnay/anyhow> |
| arboard | 3.6.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/1Password/arboard> |
| arrayvec | 0.7.6 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/bluss/arrayvec> |
| async-compression | 0.4.43 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/Nullus157/async-compression> |
| async-trait | 0.1.92 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/dtolnay/async-trait> |
| atomic-waker | 1.1.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/smol-rs/atomic-waker> |
| audioadapter | 5.0.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/HEnquist/audioadapter-rs> |
| audioadapter-buffers | 5.2.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/HEnquist/audioadapter-buffers-rs> |
| audioadapter-sample | 5.2.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/HEnquist/audioadapter-sample-rs> |
| base64 | 0.21.7 | MIT OR Apache-2.0 | macOS（编译期） | <https://github.com/marshallpierce/rust-base64> |
| base64 | 0.22.1 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/marshallpierce/rust-base64> |
| base64ct | 1.8.3 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/RustCrypto/formats> |
| bit-set | 0.8.0 | Apache-2.0 OR MIT | macOS（编译期）、Windows（编译期） | <https://github.com/contain-rs/bit-set> |
| bit-vec | 0.8.0 | Apache-2.0 OR MIT | macOS（编译期）、Windows（编译期） | <https://github.com/contain-rs/bit-vec> |
| bitflags | 1.3.2 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/bitflags/bitflags> |
| bitflags | 2.11.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/bitflags/bitflags> |
| bitflags | 2.13.2 | MIT OR Apache-2.0 | iOS | <https://github.com/bitflags/bitflags> |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/utils> |
| bytecount | 0.6.9 | Apache-2.0/MIT | macOS、Windows、iOS | <https://github.com/llogiq/bytecount> |
| camino | 1.2.2 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/camino-rs/camino> |
| camino | 1.2.6 | MIT OR Apache-2.0 | iOS | <https://github.com/camino-rs/camino> |
| cargo-platform | 0.1.9 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/rust-lang/cargo> |
| cargo-platform | 0.3.3 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/cargo> |
| cfg-if | 1.0.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/cfg-if> |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/cfg-if> |
| chacha20 | 0.9.1 | Apache-2.0 OR MIT | macOS、Windows、iOS | <https://github.com/RustCrypto/stream-ciphers> |
| chacha20poly1305 | 0.10.1 | Apache-2.0 OR MIT | macOS、Windows、iOS | <https://github.com/RustCrypto/AEADs/tree/master/chacha20poly1305> |
| chrono | 0.4.43 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/chronotope/chrono> |
| cipher | 0.4.4 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/traits> |
| clap | 4.5.60 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/clap-rs/clap> |
| clap_builder | 4.5.60 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/clap-rs/clap> |
| clap_derive | 4.5.55 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/clap-rs/clap> |
| clap_lex | 1.1.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/clap-rs/clap> |
| cocoa | 0.24.1 | MIT / Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| cocoa-foundation | 0.1.2 | MIT OR Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| colorchoice | 1.0.5 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-cli/anstyle> |
| compression-codecs | 0.4.38 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/Nullus157/async-compression> |
| compression-core | 0.4.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/Nullus157/async-compression> |
| cookie | 0.18.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/SergioBenitez/cookie-rs> |
| core-foundation | 0.10.1 | MIT OR Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| core-foundation | 0.9.4 | MIT OR Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| core-foundation-sys | 0.8.7 | MIT OR Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| core-graphics | 0.22.3 | MIT / Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| core-graphics | 0.25.0 | MIT OR Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| core-graphics-types | 0.1.3 | MIT OR Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| core-graphics-types | 0.2.0 | MIT OR Apache-2.0 | macOS | <https://github.com/servo/core-foundation-rs> |
| coreaudio-rs | 0.14.2 | MIT/Apache-2.0 | macOS | <https://github.com/RustAudio/coreaudio-rs> |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/utils> |
| crc | 3.4.0 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/mrhooray/crc-rs> |
| crc-catalog | 2.5.0 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/akhilles/crc-catalog> |
| crc32fast | 1.5.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/srijs/rust-crc32fast> |
| crossbeam-channel | 0.5.15 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/crossbeam-rs/crossbeam> |
| crossbeam-utils | 0.8.21 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/crossbeam-rs/crossbeam> |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/traits> |
| ctor | 0.8.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/mmastrac/rust-ctor> |
| ctor-proc-macro | 0.0.7 | Apache-2.0 OR MIT | macOS（编译期）、Windows（编译期） | <https://github.com/mmastrac/rust-ctor> |
| dasp_sample | 0.11.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rustaudio/sample> |
| der | 0.7.10 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/RustCrypto/formats/tree/master/der> |
| deranged | 0.5.7 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/jhpratt/deranged> |
| digest | 0.10.7 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/traits> |
| dirs | 4.0.0 | MIT OR Apache-2.0 | macOS | <https://github.com/soc/dirs-rs> |
| dirs | 6.0.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/soc/dirs-rs> |
| dirs-sys | 0.3.7 | MIT OR Apache-2.0 | macOS | <https://github.com/dirs-dev/dirs-sys-rs> |
| dirs-sys | 0.5.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dirs-dev/dirs-sys-rs> |
| displaydoc | 0.2.5 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/yaahc/displaydoc> |
| dtoa | 1.0.11 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/dtoa> |
| dyn-clone | 1.0.20 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/dyn-clone> |
| earshot | 1.2.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/pykeio/earshot> |
| embed_plist | 1.2.2 | MIT OR Apache-2.0 | macOS | <https://github.com/nvzqz/embed-plist-rs> |
| encode_unicode | 1.0.0 | Apache-2.0 OR MIT | Windows | <https://github.com/tormol/encode_unicode> |
| enum-map | 2.7.3 | MIT OR Apache-2.0 | macOS、Windows | <https://codeberg.org/xfix/enum-map> |
| enum-map-derive | 0.17.0 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://codeberg.org/xfix/enum-map> |
| env_filter | 0.1.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-cli/env_logger> |
| equivalent | 1.0.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/indexmap-rs/equivalent> |
| equivalent | 1.0.3 | Apache-2.0 OR MIT | iOS | <https://github.com/indexmap-rs/equivalent> |
| erased-serde | 0.4.9 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/erased-serde> |
| errno | 0.3.14 | MIT OR Apache-2.0 | macOS | <https://github.com/lambda-fairy/rust-errno> |
| errno | 0.3.15 | MIT OR Apache-2.0 | iOS | <https://github.com/lambda-fairy/rust-errno> |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 | macOS、Windows、iOS | <https://github.com/sfackler/rust-fallible-iterator> |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 | macOS、Windows、iOS | <https://github.com/sfackler/fallible-streaming-iterator> |
| fastrand | 2.3.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/smol-rs/fastrand> |
| fastrand | 2.5.0 | Apache-2.0 OR MIT | iOS | <https://github.com/smol-rs/fastrand> |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/image-rs/fdeflate> |
| filetime | 0.2.27 | MIT/Apache-2.0 | macOS | <https://github.com/alexcrichton/filetime> |
| flate2 | 1.1.9 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/flate2-rs> |
| fnv | 1.0.7 | Apache-2.0 / MIT | macOS、Windows | <https://github.com/servo/rust-fnv> |
| foreign-types | 0.3.2 | MIT/Apache-2.0 | macOS | <https://github.com/sfackler/foreign-types> |
| foreign-types | 0.5.0 | MIT/Apache-2.0 | macOS | <https://github.com/sfackler/foreign-types> |
| foreign-types-macros | 0.2.3 | MIT/Apache-2.0 | macOS（编译期） | <https://github.com/sfackler/foreign-types> |
| foreign-types-shared | 0.1.1 | MIT/Apache-2.0 | macOS | <https://github.com/sfackler/foreign-types> |
| foreign-types-shared | 0.3.1 | MIT/Apache-2.0 | macOS | <https://github.com/sfackler/foreign-types> |
| form_urlencoded | 1.2.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/servo/rust-url> |
| fs-err | 3.3.2 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/andrewhickman/fs-err> |
| futf | 0.1.5 | MIT / Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/futf> |
| futures | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| futures-channel | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| futures-core | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| futures-executor | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| futures-io | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| futures-macro | 0.3.32 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/rust-lang/futures-rs> |
| futures-sink | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| futures-task | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| futures-util | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/futures-rs> |
| fxhash | 0.2.1 | Apache-2.0/MIT | macOS（编译期）、Windows（编译期） | <https://github.com/cbreeden/fxhash> |
| getrandom | 0.2.17 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/rust-random/getrandom> |
| getrandom | 0.3.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/getrandom> |
| getrandom | 0.4.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/getrandom> |
| getrandom | 0.4.3 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-random/getrandom> |
| glob | 0.3.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/glob> |
| global-hotkey | 0.8.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/global-hotkey> |
| half | 2.7.1 | MIT OR Apache-2.0 | macOS | <https://github.com/VoidStarKat/half-rs> |
| hash32 | 0.3.1 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/japaric/hash32> |
| hashbrown | 0.12.3 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/rust-lang/hashbrown> |
| hashbrown | 0.14.5 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/hashbrown> |
| hashbrown | 0.15.5 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/rust-lang/hashbrown> |
| hashbrown | 0.16.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/hashbrown> |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/hashbrown> |
| hashlink | 0.10.0 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/kyren/hashlink> |
| heapless | 0.8.0 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/rust-embedded/heapless> |
| heck | 0.4.1 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/withoutboats/heck> |
| heck | 0.5.0 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/withoutboats/heck> |
| hkdf | 0.12.4 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/KDFs/> |
| hmac | 0.12.1 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/MACs> |
| html5ever | 0.29.1 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/html5ever> |
| html5ever | 0.38.0 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/html5ever> |
| http | 1.4.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/hyperium/http> |
| httparse | 1.10.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/seanmonstar/httparse> |
| hyper-tls | 0.6.0 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/hyperium/hyper-tls> |
| iana-time-zone | 0.1.65 | MIT OR Apache-2.0 | macOS | <https://github.com/strawlab/iana-time-zone> |
| ident_case | 1.0.1 | MIT/Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/TedDriggs/ident_case> |
| idna | 1.1.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/servo/rust-url/> |
| idna_adapter | 1.2.1 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/hsivonen/idna_adapter> |
| image | 0.25.9 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/image-rs/image> |
| indexmap | 1.9.3 | Apache-2.0 OR MIT | macOS（编译期）、Windows（编译期） | <https://github.com/bluss/indexmap> |
| indexmap | 2.13.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/indexmap-rs/indexmap> |
| indexmap | 2.14.2 | Apache-2.0 OR MIT | iOS | <https://github.com/indexmap-rs/indexmap> |
| inout | 0.1.4 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/utils> |
| ipnet | 2.11.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/krisprice/ipnet> |
| iri-string | 0.7.10 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/lo48576/iri-string> |
| is_terminal_polyfill | 1.70.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/polyfill-rs/is_terminal_polyfill> |
| itoa | 1.0.17 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/itoa> |
| itoa | 1.0.19 | MIT OR Apache-2.0 | iOS | <https://github.com/dtolnay/itoa> |
| json-patch | 3.0.1 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/idubrov/json-patch> |
| jsonptr | 0.6.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/chanced/jsonptr> |
| keyboard-types | 0.7.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/pyfisch/keyboard-types> |
| keyring | 3.6.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/hwchen/keyring-rs> |
| lazy_static | 1.5.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang-nursery/lazy-static.rs> |
| libc | 0.2.182 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/libc> |
| libc | 0.2.191 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/libc> |
| lock_api | 0.4.14 | MIT OR Apache-2.0 | macOS（编译期）、Windows | <https://github.com/Amanieu/parking_lot> |
| log | 0.4.29 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/log> |
| log | 0.4.35 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/log> |
| mac | 0.1.1 | MIT/Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/reem/rust-mac> |
| macos-accessibility-client | 0.0.1 | MIT OR Apache-2.0 | macOS | <https://github.com/next-slide-please/macos-accessibility-client> |
| markup5ever | 0.14.1 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/html5ever> |
| markup5ever | 0.38.0 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/html5ever> |
| match_token | 0.1.0 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/html5ever> |
| md-5 | 0.10.6 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/hashes> |
| mime | 0.3.17 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/hyperium/mime> |
| muda | 0.19.3 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/muda> |
| native-tls | 0.2.18 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-native-tls/rust-native-tls> |
| nodrop | 0.1.14 | MIT/Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/bluss/arrayvec> |
| num_cpus | 1.17.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/seanmonstar/num_cpus> |
| num_threads | 0.1.7 | MIT OR Apache-2.0 | macOS | <https://github.com/jhpratt/num_threads> |
| num-bigint | 0.4.6 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-num/num-bigint> |
| num-complex | 0.4.6 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-num/num-complex> |
| num-conv | 0.2.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/jhpratt/num-conv> |
| num-integer | 0.1.46 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-num/num-integer> |
| num-rational | 0.4.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-num/num-rational> |
| num-traits | 0.2.19 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/rust-num/num-traits> |
| once_cell | 1.21.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/matklad/once_cell> |
| once_cell | 1.21.4 | MIT OR Apache-2.0 | iOS | <https://github.com/matklad/once_cell> |
| once_cell_polyfill | 1.70.2 | MIT OR Apache-2.0 | Windows | <https://github.com/polyfill-rs/once_cell_polyfill> |
| opaque-debug | 0.3.1 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/utils> |
| osakit | 0.3.1 | MIT OR Apache-2.0 | macOS | <https://github.com/mdevils/rust-osakit> |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | macOS（编译期）、Windows | <https://github.com/Amanieu/parking_lot> |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 | macOS（编译期）、Windows | <https://github.com/Amanieu/parking_lot> |
| paste | 1.0.15 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/paste> |
| pastey | 0.1.1 | MIT OR Apache-2.0 | macOS（编译期） | <https://github.com/as1100k/pastey> |
| pathdiff | 0.2.3 | MIT/Apache-2.0 | macOS | <https://github.com/Manishearth/pathdiff> |
| pem-rfc7468 | 0.7.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/RustCrypto/formats/tree/master/pem-rfc7468> |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/servo/rust-url/> |
| pin-project-lite | 0.2.16 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/taiki-e/pin-project-lite> |
| pin-utils | 0.1.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang-nursery/pin-utils> |
| png | 0.17.16 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/image-rs/image-png> |
| png | 0.18.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/image-rs/image-png> |
| poly1305 | 0.8.0 | Apache-2.0 OR MIT | macOS、Windows、iOS | <https://github.com/RustCrypto/universal-hashes> |
| portable-atomic | 1.13.1 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/taiki-e/portable-atomic> |
| powerfmt | 0.2.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/jhpratt/powerfmt> |
| ppv-lite86 | 0.2.21 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/cryptocorrosion/cryptocorrosion> |
| primal-check | 0.3.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/huonw/primal> |
| proc-macro-hack | 0.5.20+deprecated | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/proc-macro-hack> |
| proc-macro2 | 1.0.106 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/proc-macro2> |
| proc-macro2 | 1.0.107 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/dtolnay/proc-macro2> |
| qrcode | 0.14.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/kennytm/qrcode-rust> |
| quick-error | 2.0.1 | MIT/Apache-2.0 | macOS | <http://github.com/tailhook/quick-error> |
| quote | 1.0.44 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/quote> |
| quote | 1.0.47 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/dtolnay/quote> |
| rand | 0.8.5 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/rust-random/rand> |
| rand | 0.9.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/rand> |
| rand_chacha | 0.3.1 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/rust-random/rand> |
| rand_chacha | 0.9.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/rand> |
| rand_core | 0.6.4 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/rust-random/rand> |
| rand_core | 0.9.5 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/rand> |
| regex | 1.12.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/regex> |
| regex-automata | 0.4.14 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/regex> |
| regex-syntax | 0.8.9 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/regex> |
| reqwest | 0.12.28 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/seanmonstar/reqwest> |
| reqwest | 0.13.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/seanmonstar/reqwest> |
| rodio | 0.23.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/RustAudio/rodio> |
| rtrb | 0.4.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/mgeier/rtrb> |
| rubato | 5.0.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/HEnquist/rubato> |
| rustc-hash | 2.1.3 | Apache-2.0 OR MIT | macOS、Windows、iOS | <https://github.com/rust-lang/rustc-hash> |
| rustfft | 6.4.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/ejmahler/RustFFT> |
| rustls-pki-types | 1.14.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rustls/pki-types> |
| rustls-platform-verifier | 0.6.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rustls/rustls-platform-verifier> |
| rustversion | 1.0.22 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/rustversion> |
| rustversion | 1.0.23 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/dtolnay/rustversion> |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 | macOS（编译期）、Windows | <https://github.com/bluss/scopeguard> |
| security-framework | 3.7.0 | MIT OR Apache-2.0 | macOS | <https://github.com/kornelski/rust-security-framework> |
| security-framework-sys | 2.17.0 | MIT OR Apache-2.0 | macOS | <https://github.com/kornelski/rust-security-framework> |
| semver | 1.0.27 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/semver> |
| semver | 1.0.28 | MIT OR Apache-2.0 | iOS | <https://github.com/dtolnay/semver> |
| seq-macro | 0.3.6 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期）、iOS（编译期） | <https://github.com/dtolnay/seq-macro> |
| serde | 1.0.228 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/serde-rs/serde> |
| serde | 1.0.229 | MIT OR Apache-2.0 | iOS | <https://github.com/serde-rs/serde> |
| serde_core | 1.0.228 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/serde-rs/serde> |
| serde_core | 1.0.229 | MIT OR Apache-2.0 | iOS | <https://github.com/serde-rs/serde> |
| serde_derive | 1.0.228 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/serde-rs/serde> |
| serde_derive | 1.0.229 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/serde-rs/serde> |
| serde_derive_internals | 0.29.1 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/serde-rs/serde> |
| serde_json | 1.0.149 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/serde-rs/json> |
| serde_json | 1.0.154 | MIT OR Apache-2.0 | iOS | <https://github.com/serde-rs/json> |
| serde_repr | 0.1.20 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/serde-repr> |
| serde_spanned | 1.0.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/toml-rs/toml> |
| serde_spanned | 1.1.3 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/toml-rs/toml> |
| serde_urlencoded | 0.7.1 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/nox/serde_urlencoded> |
| serde_with | 3.16.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/jonasbb/serde_with/> |
| serde_with_macros | 3.16.1 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/jonasbb/serde_with/> |
| serde-untagged | 0.1.9 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/serde-untagged> |
| serialize-to-javascript | 0.1.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/chippers/serialize-to-javascript> |
| serialize-to-javascript-impl | 0.1.2 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/chippers/serialize-to-javascript> |
| servo_arc | 0.2.0 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/servo> |
| servo_arc | 0.4.3 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/stylo> |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/hashes> |
| signal-hook | 0.3.18 | Apache-2.0/MIT | macOS | <https://github.com/vorner/signal-hook> |
| signal-hook-registry | 1.4.8 | MIT OR Apache-2.0 | macOS | <https://github.com/vorner/signal-hook> |
| siphasher | 0.3.11 | MIT/Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/jedisct1/rust-siphash> |
| siphasher | 1.0.2 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/jedisct1/rust-siphash> |
| siphasher | 1.0.4 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/jedisct1/rust-siphash> |
| smallvec | 1.15.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/servo/rust-smallvec> |
| smallvec | 1.16.6 | MIT OR Apache-2.0 | iOS | <https://github.com/smallvec/smallvec> |
| socket2 | 0.6.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/socket2> |
| socks | 0.3.4 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/sfackler/rust-socks> |
| softbuffer | 0.4.8 | MIT OR Apache-2.0 | Windows | <https://github.com/rust-windowing/softbuffer> |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/storyyeller/stable_deref_trait> |
| static_assertions | 1.1.0 | MIT OR Apache-2.0 | iOS | <https://github.com/nvzqz/static-assertions-rs> |
| strength_reduce | 0.2.4 | MIT OR Apache-2.0 | macOS、Windows | <http://github.com/ejmahler/strength_reduce> |
| string_cache | 0.8.9 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/string-cache> |
| string_cache | 0.9.0 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/string-cache> |
| swift-rs | 1.0.7 | MIT OR Apache-2.0 | macOS（编译期） | <https://github.com/Brendonovich/swift-rs> |
| symphonia-adapter-libopus | 0.2.9 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/aschey/symphonia-adapters> |
| syn | 1.0.109 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/syn> |
| syn | 2.0.117 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/syn> |
| syn | 2.0.119 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/dtolnay/syn> |
| syn | 3.0.10 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/dtolnay/syn> |
| sys-locale | 0.3.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/1Password/sys-locale> |
| system-configuration | 0.7.0 | MIT OR Apache-2.0 | macOS | <https://github.com/mullvad/system-configuration-rs> |
| system-configuration-sys | 0.6.0 | MIT OR Apache-2.0 | macOS | <https://github.com/mullvad/system-configuration-rs> |
| tar | 0.4.44 | MIT OR Apache-2.0 | macOS | <https://github.com/alexcrichton/tar-rs> |
| tauri | 2.11.5 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/tauri> |
| tauri-codegen | 2.6.3 | Apache-2.0 OR MIT | macOS（编译期）、Windows（编译期） | <https://github.com/tauri-apps/tauri> |
| tauri-macros | 2.6.3 | Apache-2.0 OR MIT | macOS（编译期）、Windows（编译期） | <https://github.com/tauri-apps/tauri> |
| tauri-nspanel | 2.1.0 | MIT OR Apache-2.0 | macOS | <https://github.com/ahkohd/tauri-nspanel> |
| tauri-plugin-autostart | 2.5.1 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-clipboard-manager | 2.3.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-dialog | 2.6.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-fs | 2.4.5 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-global-shortcut | 2.3.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-log | 2.8.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-opener | 2.5.3 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-os | 2.3.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-process | 2.3.1 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-single-instance | 2.4.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-store | 2.4.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-plugin-updater | 2.10.1 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/plugins-workspace> |
| tauri-runtime | 2.11.3 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/tauri> |
| tauri-runtime-wry | 2.11.4 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/tauri> |
| tauri-utils | 2.9.3 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/tauri> |
| tempfile | 3.25.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/Stebalien/tempfile> |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | iOS | <https://github.com/Stebalien/tempfile> |
| tendril | 0.4.3 | MIT/Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/tendril> |
| tendril | 0.5.1 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/html5ever> |
| thiserror | 1.0.69 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/thiserror> |
| thiserror | 2.0.18 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/thiserror> |
| thiserror | 2.0.21 | MIT OR Apache-2.0 | iOS | <https://github.com/dtolnay/thiserror> |
| thiserror-impl | 1.0.69 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/thiserror> |
| thiserror-impl | 2.0.18 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/thiserror> |
| thiserror-impl | 2.0.21 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/dtolnay/thiserror> |
| time | 0.3.47 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/time-rs/time> |
| time-core | 0.1.8 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/time-rs/time> |
| time-macros | 0.2.27 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/time-rs/time> |
| tokio-rustls | 0.26.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rustls/tokio-rustls> |
| toml | 0.9.12+spec-1.1.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/toml-rs/toml> |
| toml | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/toml-rs/toml> |
| toml_datetime | 0.7.5+spec-1.1.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/toml-rs/toml> |
| toml_datetime | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/toml-rs/toml> |
| toml_parser | 1.0.9+spec-1.1.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/toml-rs/toml> |
| toml_parser | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/toml-rs/toml> |
| toml_writer | 1.0.6+spec-1.1.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/toml-rs/toml> |
| toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 | iOS（编译期） | <https://github.com/toml-rs/toml> |
| transpose | 0.2.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/ejmahler/transpose> |
| tray-icon | 0.24.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/tauri-apps/tray-icon> |
| typeid | 1.0.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/typeid> |
| typenum | 1.19.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/paholg/typenum> |
| typenum | 1.20.1 | MIT OR Apache-2.0 | iOS | <https://github.com/paholg/typenum> |
| unic-char-property | 0.9.0 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/open-i18n/rust-unic/> |
| unic-char-range | 0.9.0 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/open-i18n/rust-unic/> |
| unic-common | 0.9.0 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/open-i18n/rust-unic/> |
| unic-ucd-ident | 0.9.0 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/open-i18n/rust-unic/> |
| unic-ucd-version | 0.9.0 | MIT/Apache-2.0 | macOS、Windows | <https://github.com/open-i18n/rust-unic/> |
| unicode-segmentation | 1.12.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/unicode-rs/unicode-segmentation> |
| unicode-segmentation | 1.13.3 | MIT OR Apache-2.0 | iOS | <https://github.com/unicode-rs/unicode-segmentation> |
| unicode-width | 0.2.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/unicode-rs/unicode-width> |
| universal-hash | 0.5.1 | MIT OR Apache-2.0 | macOS、Windows、iOS | <https://github.com/RustCrypto/traits> |
| unty | 0.0.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/bincode-org/unty> |
| ureq | 3.2.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/algesten/ureq> |
| ureq-proto | 0.5.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/algesten/ureq-proto> |
| url | 2.5.8 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/servo/rust-url> |
| utf-8 | 0.7.6 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/SimonSapin/rust-utf8> |
| utf8_iter | 1.0.4 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/hsivonen/utf8_iter> |
| utf8parse | 0.2.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/alacritty/vte> |
| uuid | 1.21.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/uuid-rs/uuid> |
| uuid | 1.29.3 | Apache-2.0 OR MIT | iOS | <https://github.com/uuid-rs/uuid> |
| value-bag | 1.12.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/sval-rs/value-bag> |
| web_atoms | 0.2.5 | MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/html5ever> |
| weezl | 0.1.12 | MIT OR Apache-2.0 | macOS | <https://github.com/image-rs/weezl> |
| widestring | 1.2.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/VoidStarKat/widestring-rs> |
| winapi | 0.3.9 | MIT/Apache-2.0 | Windows | <https://github.com/retep998/winapi-rs> |
| window-vibrancy | 0.6.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/tauri-plugin-vibrancy> |
| windows | 0.58.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows | 0.61.3 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows | 0.62.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows_x86_64_msvc | 0.52.6 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows_x86_64_msvc | 0.53.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-collections | 0.2.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-core | 0.58.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-core | 0.61.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-core | 0.62.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-future | 0.2.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-future | 0.3.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-implement | 0.58.0 | MIT OR Apache-2.0 | Windows（编译期） | <https://github.com/microsoft/windows-rs> |
| windows-implement | 0.60.2 | MIT OR Apache-2.0 | Windows（编译期） | <https://github.com/microsoft/windows-rs> |
| windows-interface | 0.58.0 | MIT OR Apache-2.0 | Windows（编译期） | <https://github.com/microsoft/windows-rs> |
| windows-interface | 0.59.3 | MIT OR Apache-2.0 | Windows（编译期） | <https://github.com/microsoft/windows-rs> |
| windows-link | 0.1.3 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-link | 0.2.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-numerics | 0.2.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-registry | 0.6.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-result | 0.2.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-result | 0.3.4 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-result | 0.4.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-strings | 0.1.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-strings | 0.4.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-sys | 0.59.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-sys | 0.60.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-targets | 0.52.6 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-targets | 0.53.5 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-threading | 0.1.0 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| windows-version | 0.1.7 | MIT OR Apache-2.0 | Windows | <https://github.com/microsoft/windows-rs> |
| wry | 0.55.1 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/wry> |
| xattr | 1.6.1 | MIT OR Apache-2.0 | macOS | <https://github.com/Stebalien/xattr> |
| zeroize | 1.8.2 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/RustCrypto/utils> |
| zeroize | 1.9.2 | Apache-2.0 OR MIT | iOS | <https://github.com/RustCrypto/utils> |

### MIT

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| auto-launch | 0.5.0 | MIT | macOS、Windows | <https://github.com/zzzgydi/auto-launch> |
| bincode | 2.0.1 | MIT | macOS、Windows | <https://github.com/bincode-org/bincode> |
| bincode_derive | 2.0.1 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/bincode-org/bincode> |
| block | 0.1.6 | MIT | macOS | <http://github.com/SSheldon/rust-block> |
| block2 | 0.6.2 | MIT | macOS | <https://github.com/madsmtm/objc2> |
| byte-unit | 5.2.0 | MIT | macOS、Windows | <https://github.com/magiclen/byte-unit> |
| bytes | 1.11.1 | MIT | macOS、Windows | <https://github.com/tokio-rs/bytes> |
| bytes | 1.12.2 | MIT | iOS | <https://github.com/tokio-rs/bytes> |
| cargo_metadata | 0.19.2 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/oli-obk/cargo_metadata> |
| cargo_metadata | 0.23.1 | MIT | iOS | <https://github.com/oli-obk/cargo_metadata> |
| cfb | 0.7.3 | MIT | macOS、Windows | <https://github.com/mdsteele/rust-cfb> |
| console | 0.16.3 | MIT | macOS、Windows | <https://github.com/console-rs/console> |
| convert_case | 0.4.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/rutrum/convert-case> |
| darling | 0.21.3 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/TedDriggs/darling> |
| darling_core | 0.21.3 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/TedDriggs/darling> |
| darling_macro | 0.21.3 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/TedDriggs/darling> |
| derive_more | 0.99.20 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/JelteF/derive_more> |
| derive_more | 2.1.1 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/JelteF/derive_more> |
| derive_more-impl | 2.1.1 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/JelteF/derive_more> |
| dispatch | 0.2.0 | MIT | macOS | <http://github.com/SSheldon/rust-dispatch> |
| dom_query | 0.27.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/niklak/dom_query> |
| enigo | 0.6.1 | MIT | macOS、Windows | <https://github.com/enigo-rs/enigo> |
| extended | 0.1.0 | MIT | macOS、Windows | <https://github.com/depp/extended-rs> |
| fax | 0.2.6 | MIT | macOS | <https://github.com/pdf-rs/fax> |
| fax_derive | 0.2.0 | MIT | macOS（编译期） | <https://github.com/pdf-rs/fax> |
| fern | 0.7.1 | MIT | macOS、Windows | <https://github.com/daboross/fern> |
| generic-array | 0.14.7 | MIT | macOS、Windows、iOS | <https://github.com/fizyk20/generic-array> |
| h2 | 0.4.13 | MIT | macOS、Windows | <https://github.com/hyperium/h2> |
| handy-keys | 0.3.5 | MIT | macOS、Windows | <https://github.com/handy-computer/handy-keys> |
| handy-recorder | 0.1.1 | MIT | macOS、Windows | <https://github.com/handy-computer/handy-recorder> |
| http-body | 1.0.1 | MIT | macOS、Windows | <https://github.com/hyperium/http-body> |
| http-body-util | 0.1.3 | MIT | macOS、Windows | <https://github.com/hyperium/http-body> |
| http-range | 0.1.5 | MIT | macOS、Windows | <https://github.com/bancek/rust-http-range> |
| hyper | 1.8.1 | MIT | macOS、Windows | <https://github.com/hyperium/hyper> |
| hyper-util | 0.1.20 | MIT | macOS、Windows | <https://github.com/hyperium/hyper-util> |
| ico | 0.5.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/mdsteele/rust-ico> |
| indicatif | 0.18.4 | MIT | macOS、Windows | <https://github.com/console-rs/indicatif> |
| infer | 0.19.0 | MIT | macOS、Windows | <https://github.com/bojand/infer> |
| jieba-macros | 0.11.0 | MIT | macOS（编译期）、Windows（编译期）、iOS（编译期） | <https://github.com/messense/jieba-rs> |
| jieba-rs | 0.11.0 | MIT | macOS、Windows、iOS | <https://github.com/messense/jieba-rs> |
| kuchikiki | 0.8.8-speedreader | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/brave/kuchikiki> |
| libsqlite3-sys | 0.35.0 | MIT | macOS、Windows、iOS | <https://github.com/rusqlite/rusqlite> |
| malloc_buf | 0.0.6 | MIT | macOS | <https://github.com/SSheldon/malloc_buf> |
| matches | 0.1.10 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/SimonSapin/rust-std-candidates> |
| minisign-verify | 0.2.4 | MIT | macOS、Windows | <https://github.com/jedisct1/rust-minisign-verify> |
| mio | 1.1.1 | MIT | macOS、Windows | <https://github.com/tokio-rs/mio> |
| natural | 0.5.0 | MIT | macOS、Windows | <https://github.com/cjqed/rs-natural> |
| new_debug_unreachable | 1.0.6 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/mbrubeck/rust-debug-unreachable> |
| nix | 0.30.1 | MIT | macOS | <https://github.com/nix-rust/nix> |
| objc | 0.2.7 | MIT | macOS | <http://github.com/SSheldon/rust-objc> |
| objc2 | 0.6.4 | MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-encode | 4.1.0 | MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-foundation | 0.3.2 | MIT | macOS | <https://github.com/madsmtm/objc2> |
| open | 5.3.3 | MIT | macOS、Windows | <https://github.com/Byron/open-rs> |
| os_info | 3.14.0 | MIT | macOS、Windows | <https://github.com/stanislav-tkach/os_info> |
| phf | 0.10.1 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/sfackler/rust-phf> |
| phf | 0.11.3 | MIT | macOS、Windows | <https://github.com/rust-phf/rust-phf> |
| phf | 0.13.1 | MIT | macOS、Windows | <https://github.com/rust-phf/rust-phf> |
| phf | 0.8.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/sfackler/rust-phf> |
| phf_generator | 0.10.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/sfackler/rust-phf> |
| phf_generator | 0.13.1 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/rust-phf/rust-phf> |
| phf_macros | 0.10.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/sfackler/rust-phf> |
| phf_macros | 0.13.1 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/rust-phf/rust-phf> |
| phf_shared | 0.10.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/sfackler/rust-phf> |
| phf_shared | 0.11.3 | MIT | macOS、Windows | <https://github.com/rust-phf/rust-phf> |
| phf_shared | 0.13.1 | MIT | macOS、Windows | <https://github.com/rust-phf/rust-phf> |
| phf_shared | 0.8.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/sfackler/rust-phf> |
| pinyin | 0.11.0 | MIT | macOS、Windows、iOS | <https://github.com/mozillazg/rust-pinyin> |
| plist | 1.8.0 | MIT | macOS、Windows | <https://github.com/ebarnard/rust-plist/> |
| precomputed-hash | 0.1.1 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/emilio/precomputed-hash> |
| quick-xml | 0.38.4 | MIT | macOS、Windows | <https://github.com/tafia/quick-xml> |
| rdev | 0.5.0-2 | MIT | macOS、Windows | <https://github.com/Narsil/rdev> |
| realfft | 3.5.0 | MIT | macOS、Windows | <https://github.com/HEnquist/realfft> |
| rfd | 0.16.0 | MIT | macOS、Windows | <https://github.com/PolyMeilex/rfd> |
| rusqlite | 0.37.0 | MIT | macOS、Windows、iOS | <https://github.com/rusqlite/rusqlite> |
| rust_decimal | 1.40.0 | MIT | macOS、Windows | <https://github.com/paupino/rust-decimal> |
| schannel | 0.1.28 | MIT | Windows | <https://github.com/steffengy/schannel-rs> |
| schemars | 0.8.22 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/GREsau/schemars> |
| schemars_derive | 0.8.22 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/GREsau/schemars> |
| simd-adler32 | 0.3.8 | MIT | macOS、Windows | <https://github.com/mcountryman/simd-adler32> |
| slab | 0.4.12 | MIT | macOS、Windows | <https://github.com/tokio-rs/slab> |
| specta | 2.0.0-rc.22 | MIT | macOS、Windows | <https://github.com/oscartbeaumont/specta> |
| specta-macros | 2.0.0-rc.18 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/oscartbeaumont/specta> |
| specta-serde | 0.0.9 | MIT | macOS、Windows | <https://github.com/oscartbeaumont/specta> |
| specta-typescript | 0.0.9 | MIT | macOS、Windows | <https://github.com/oscartbeaumont/specta> |
| strsim | 0.11.1 | MIT | macOS、Windows | <https://github.com/rapidfuzz/strsim-rs> |
| strum | 0.24.1 | MIT | macOS、Windows | <https://github.com/Peternator7/strum> |
| strum_macros | 0.24.3 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/Peternator7/strum> |
| synstructure | 0.13.2 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/mystor/synstructure> |
| tauri-plugin-macos-permissions | 2.3.0 | MIT | macOS、Windows | <https://github.com/ayangweb/tauri-plugin-macos-permissions> |
| tauri-specta | 2.0.0-rc.21 | MIT | macOS、Windows | <https://github.com/oscartbeaumont/tauri-specta> |
| tauri-specta-macros | 2.0.0-rc.16 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/oscartbeaumont/tauri-specta> |
| tiff | 0.10.3 | MIT | macOS | <https://github.com/image-rs/image-tiff> |
| tokio | 1.49.0 | MIT | macOS、Windows | <https://github.com/tokio-rs/tokio> |
| tokio-macros | 2.6.0 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/tokio-rs/tokio> |
| tokio-native-tls | 0.3.1 | MIT | macOS、Windows | <https://github.com/tokio-rs/tls> |
| tokio-util | 0.7.18 | MIT | macOS、Windows | <https://github.com/tokio-rs/tokio> |
| tower | 0.5.3 | MIT | macOS、Windows | <https://github.com/tower-rs/tower> |
| tower-http | 0.6.8 | MIT | macOS、Windows | <https://github.com/tower-rs/tower-http> |
| tower-layer | 0.3.3 | MIT | macOS、Windows | <https://github.com/tower-rs/tower> |
| tower-service | 0.3.3 | MIT | macOS、Windows | <https://github.com/tower-rs/tower> |
| tracing | 0.1.44 | MIT | macOS、Windows | <https://github.com/tokio-rs/tracing> |
| tracing-attributes | 0.1.31 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/tokio-rs/tracing> |
| tracing-core | 0.1.36 | MIT | macOS、Windows | <https://github.com/tokio-rs/tracing> |
| transcribe-cpp | 0.4.2 | MIT | macOS、Windows | <https://github.com/handy-computer/transcribe.cpp> |
| transcribe-cpp-sys | 0.4.2 | MIT | macOS、Windows | <https://github.com/handy-computer/transcribe.cpp> |
| try-lock | 0.2.5 | MIT | macOS、Windows | <https://github.com/seanmonstar/try-lock> |
| unit-prefix | 0.5.2 | MIT | macOS、Windows | <https://codeberg.org/commons-rs/unit-prefix> |
| urlpattern | 0.3.0 | MIT | macOS、Windows | <https://github.com/denoland/rust-urlpattern> |
| utf8-width | 0.1.8 | MIT | macOS、Windows | <https://github.com/magiclen/utf8-width> |
| virtue | 0.0.18 | MIT | macOS（编译期）、Windows（编译期） | <https://github.com/bincode-org/virtue> |
| want | 0.3.1 | MIT | macOS、Windows | <https://github.com/seanmonstar/want> |
| webview2-com | 0.38.2 | MIT | Windows | <https://github.com/wravery/webview2-rs> |
| webview2-com-macros | 0.8.1 | MIT | Windows（编译期） | <https://github.com/wravery/webview2-rs> |
| webview2-com-sys | 0.38.2 | MIT | Windows | <https://github.com/wravery/webview2-rs> |
| whatlang | 0.16.4 | MIT | macOS、Windows | <https://github.com/greyblake/whatlang-rs> |
| windowfunctions | 0.1.1 | MIT | macOS、Windows | <https://github.com/HEnquist/windowfunctions-rs> |
| winnow | 0.7.14 | MIT | macOS、Windows | <https://github.com/winnow-rs/winnow> |
| winnow | 1.0.5 | MIT | iOS（编译期） | <https://github.com/winnow-rs/winnow> |
| winreg | 0.10.1 | MIT | Windows | <https://github.com/gentoo90/winreg-rs> |
| winreg | 0.55.0 | MIT | Windows | <https://github.com/gentoo90/winreg-rs> |
| zip | 4.6.1 | MIT | Windows | <https://github.com/zip-rs/zip2> |
| zmij | 1.0.21 | MIT | macOS、Windows | <https://github.com/dtolnay/zmij> |
| zmij | 1.0.23 | MIT | iOS | <https://github.com/dtolnay/zmij> |

### MPL-2.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| cssparser | 0.29.6 | MPL-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/rust-cssparser> |
| cssparser | 0.36.0 | MPL-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/rust-cssparser> |
| cssparser-macros | 0.6.1 | MPL-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/rust-cssparser> |
| dtoa-short | 0.3.5 | MPL-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/upsuper/dtoa-short> |
| option-ext | 0.2.0 | MPL-2.0 | macOS、Windows | <https://github.com/soc/option-ext> |
| selectors | 0.24.0 | MPL-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/servo> |
| selectors | 0.36.1 | MPL-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/servo/stylo> |
| symphonia | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-bundle-flac | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-bundle-mp3 | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-aac | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-adpcm | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-alac | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-pcm | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-vorbis | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-core | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-isomp4 | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-mkv | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-ogg | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-riff | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-metadata | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| symphonia-utils-xiph | 0.5.5 | MPL-2.0 | macOS、Windows | <https://github.com/pdeljanov/Symphonia> |
| uniffi | 0.33.0 | MPL-2.0 | iOS | <https://github.com/mozilla/uniffi-rs> |
| uniffi_core | 0.33.0 | MPL-2.0 | iOS | <https://github.com/mozilla/uniffi-rs> |
| uniffi_internal_macros | 0.33.0 | MPL-2.0 | iOS（编译期） | <https://github.com/mozilla/uniffi-rs> |
| uniffi_macros | 0.33.0 | MPL-2.0 | iOS（编译期） | <https://github.com/mozilla/uniffi-rs> |
| uniffi_meta | 0.33.0 | MPL-2.0 | iOS（编译期） | <https://github.com/mozilla/uniffi-rs> |
| uniffi_pipeline | 0.33.0 | MPL-2.0 | iOS | <https://github.com/mozilla/uniffi-rs> |

### MIT OR Apache-2.0 OR Zlib

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| bytemuck | 1.25.0 | Zlib OR Apache-2.0 OR MIT | macOS、Windows | <https://github.com/Lokathor/bytemuck> |
| dispatch2 | 0.3.0 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 | macOS、Windows | <https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide> |
| objc2-app-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-audio-toolbox | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-av-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-cloud-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-audio | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-audio-types | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-data | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-graphics | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-image | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-text | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-core-video | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-exception-helper | 0.1.1 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-metal | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-osa-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-quartz-core | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-security | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-service-management | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| objc2-web-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib | macOS、Windows | <https://github.com/rust-windowing/raw-window-handle> |
| visibility | 0.1.1 | Zlib OR MIT OR Apache-2.0 | macOS（编译期）、Windows（编译期） | <https://github.com/danielhenrymantilla/visibility.rs> |
| zune-core | 0.4.12 | MIT OR Apache-2.0 OR Zlib | macOS | <https://github.com/etemesi254/zune-image/tree/dev/zune-core> |
| zune-jpeg | 0.4.21 | MIT OR Apache-2.0 OR Zlib | macOS | <https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg> |

### Unicode-3.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| icu_collections | 2.1.1 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| icu_locale_core | 2.1.1 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| icu_normalizer | 2.1.1 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| icu_normalizer_data | 2.1.1 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| icu_properties | 2.1.2 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| icu_properties_data | 2.1.2 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| icu_provider | 2.1.1 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| litemap | 0.8.1 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| potential_utf | 0.1.4 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| tinystr | 0.8.2 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| writeable | 0.6.2 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| yoke | 0.8.1 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| yoke-derive | 0.8.1 | Unicode-3.0 | macOS（编译期）、Windows（编译期） | <https://github.com/unicode-org/icu4x> |
| zerofrom | 0.1.6 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| zerofrom-derive | 0.1.6 | Unicode-3.0 | macOS（编译期）、Windows（编译期） | <https://github.com/unicode-org/icu4x> |
| zerotrie | 0.2.3 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| zerovec | 0.11.5 | Unicode-3.0 | macOS、Windows | <https://github.com/unicode-org/icu4x> |
| zerovec-derive | 0.11.2 | Unicode-3.0 | macOS（编译期）、Windows（编译期） | <https://github.com/unicode-org/icu4x> |

### Apache-2.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| cpal | 0.18.2 | Apache-2.0 | macOS、Windows | <https://github.com/RustAudio/cpal> |
| ferrous-opencc | 0.2.3 | Apache-2.0 | macOS、Windows | <https://github.com/apoint123/ferrous-opencc> |
| ferrous-opencc-compiler | 0.1.0 | Apache-2.0 | macOS、Windows | <https://crates.io/crates/ferrous-opencc-compiler> |
| flacenc | 0.5.1 | Apache-2.0 | macOS、Windows、iOS | <https://github.com/yotarok/flacenc-rs/> |
| gethostname | 1.1.0 | Apache-2.0 | macOS、Windows | <https://codeberg.org/swsnr/gethostname.rs> |
| handy-cpal | 0.18.2 | Apache-2.0 | macOS、Windows | <https://github.com/handy-computer/cpal> |
| hf-hub | 0.5.0 | Apache-2.0 | macOS、Windows | <https://github.com/huggingface/hf-hub> |
| hound | 3.5.1 | Apache-2.0 | macOS、Windows | <https://github.com/ruuda/hound> |
| isolang | 2.4.0 | Apache-2.0 | macOS、Windows | <https://github.com/humenda/isolang-rs> |
| rusqlite_migration | 2.3.0 | Apache-2.0 | macOS、Windows | <https://github.com/cljoly/rusqlite_migration> |
| sync_wrapper | 1.0.2 | Apache-2.0 | macOS、Windows | <https://github.com/Actyx/sync_wrapper> |
| tao | 0.35.3 | Apache-2.0 | macOS、Windows | <https://github.com/tauri-apps/tao> |

### MIT OR Unlicense

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| aho-corasick | 1.1.4 | Unlicense OR MIT | macOS、Windows | <https://github.com/BurntSushi/aho-corasick> |
| byteorder | 1.5.0 | Unlicense OR MIT | macOS、Windows | <https://github.com/BurntSushi/byteorder> |
| byteorder | 1.5.1 | Unlicense OR MIT | iOS | <https://github.com/BurntSushi/byteorder> |
| byteorder-lite | 0.1.0 | Unlicense OR MIT | macOS、Windows | <https://github.com/image-rs/byteorder-lite> |
| fst | 0.4.7 | Unlicense/MIT | macOS、Windows | <https://github.com/BurntSushi/fst> |
| memchr | 2.8.0 | Unlicense OR MIT | macOS、Windows | <https://github.com/BurntSushi/memchr> |
| memchr | 2.8.3 | Unlicense OR MIT | iOS | <https://github.com/BurntSushi/memchr> |
| same-file | 1.0.6 | Unlicense/MIT | macOS、Windows | <https://github.com/BurntSushi/same-file> |
| walkdir | 2.5.0 | Unlicense/MIT | macOS、Windows | <https://github.com/BurntSushi/walkdir> |
| winapi-util | 0.1.11 | Unlicense OR MIT | Windows | <https://github.com/BurntSushi/winapi-util> |

### BSD-3-Clause

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| alloc-no-stdlib | 2.0.4 | BSD-3-Clause | macOS、Windows | <https://github.com/dropbox/rust-alloc-no-stdlib> |
| alloc-stdlib | 0.2.2 | BSD-3-Clause | macOS、Windows | <https://github.com/dropbox/rust-alloc-no-stdlib> |
| opusic-sys | 0.7.7 | BSD-3-Clause | macOS、Windows | <https://github.com/DoumanAsh/opusic-sys> |
| subtle | 2.6.1 | BSD-3-Clause | macOS、Windows、iOS | <https://github.com/dalek-cryptography/subtle> |

### MIT OR Apache-2.0 OR BSD-2-Clause

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| mach2 | 0.6.0 | BSD-2-Clause OR MIT OR Apache-2.0 | macOS | <https://github.com/JohnTitor/mach2> |
| zerocopy | 0.8.39 | BSD-2-Clause OR Apache-2.0 OR MIT | macOS、Windows | <https://github.com/google/zerocopy> |
| zerocopy-derive | 0.8.39 | BSD-2-Clause OR Apache-2.0 OR MIT | macOS（编译期） | <https://github.com/google/zerocopy> |

### (MIT OR Apache-2.0) AND Unicode-3.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| unicode-ident | 1.0.24 | (MIT OR Apache-2.0) AND Unicode-3.0 | macOS（编译期）、Windows（编译期） | <https://github.com/dtolnay/unicode-ident> |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | iOS（编译期） | <https://github.com/dtolnay/unicode-ident> |

### Apache-2.0 OR BSD-3-Clause

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| moxcms | 0.7.11 | BSD-3-Clause OR Apache-2.0 | macOS、Windows | <https://github.com/awxkee/moxcms> |
| pxfm | 0.1.27 | BSD-3-Clause OR Apache-2.0 | macOS、Windows | <https://github.com/awxkee/pxfm> |

### BSL-1.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| clipboard-win | 5.4.1 | BSL-1.0 | Windows | <https://github.com/DoumanAsh/clipboard-win> |
| error-code | 3.3.2 | BSL-1.0 | Windows | <https://github.com/DoumanAsh/error-code> |

### CDLA-Permissive-2.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| webpki-root-certs | 1.0.6 | CDLA-Permissive-2.0 | macOS、Windows | <https://github.com/rustls/webpki-roots> |
| webpki-roots | 1.0.8 | CDLA-Permissive-2.0 | macOS、Windows | <https://github.com/rustls/webpki-roots> |

### ISC

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| rustls-webpki | 0.103.16 | ISC | macOS、Windows | <https://github.com/rustls/webpki> |
| untrusted | 0.9.0 | ISC | macOS、Windows | <https://github.com/briansmith/untrusted> |

### MIT OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| rustix | 1.1.3 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | macOS | <https://github.com/bytecodealliance/rustix> |
| rustix | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | iOS | <https://github.com/bytecodealliance/rustix> |

### MIT OR Apache-2.0 OR ISC

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| hyper-rustls | 0.27.7 | Apache-2.0 OR ISC OR MIT | macOS、Windows | <https://github.com/rustls/hyper-rustls> |
| rustls | 0.23.46 | Apache-2.0 OR ISC OR MIT | macOS、Windows | <https://github.com/rustls/rustls> |

### MIT OR BSD-3-Clause

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| brotli-decompressor | 5.0.0 | BSD-3-Clause/MIT | macOS、Windows | <https://github.com/dropbox/rust-brotli-decompressor> |
| rust-stemmers | 1.2.0 | MIT/BSD-3-Clause | macOS、Windows | <https://github.com/CurrySoftware/rust-stemmers> |

### Zlib

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| foldhash | 0.1.5 | Zlib | macOS、Windows、iOS | <https://github.com/orlp/foldhash> |
| foldhash | 0.2.0 | Zlib | macOS（编译期）、Windows（编译期） | <https://github.com/orlp/foldhash> |

### (MIT OR Apache-2.0) AND BSD-3-Clause

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| encoding_rs | 0.8.35 | (Apache-2.0 OR MIT) AND BSD-3-Clause | macOS、Windows | <https://github.com/hsivonen/encoding_rs> |

### Apache-2.0 AND ISC

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| ring | 0.17.14 | Apache-2.0 AND ISC | macOS、Windows | <https://github.com/briansmith/ring> |

### Apache-2.0 AND MIT

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| dpi | 0.1.2 | Apache-2.0 AND MIT | macOS、Windows | <https://github.com/rust-windowing/winit> |

### Apache-2.0 OR 0BSD

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| audio-codec-algorithms | 0.8.1 | 0BSD OR Apache-2.0 | macOS、Windows | <https://github.com/karip/audio-codec-algorithms> |

### Apache-2.0 OR BSL-1.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| ryu | 1.0.23 | Apache-2.0 OR BSL-1.0 | macOS、Windows | <https://github.com/dtolnay/ryu> |

### BSD-2-Clause

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| Inflector | 0.11.4 | BSD-2-Clause | macOS（编译期）、Windows（编译期） | <https://github.com/whatisinternet/inflector> |

### BSD-3-Clause AND MIT

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| brotli | 8.0.2 | BSD-3-Clause AND MIT | macOS、Windows | <https://github.com/dropbox/rust-brotli> |

### MIT OR Apache-2.0 OR 0BSD

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | macOS、Windows | <https://github.com/oyvindln/adler2> |

### MIT-0 OR Apache-2.0 OR CC0-1.0

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 | macOS、Windows | <https://gitlab.com/kornelski/dunce> |

## 许可证全文

同一份正文只放一次；正文上面逐包列出它们自己的版权行（从各包的许可证文件里原样摘出，没有版权行的包只列包名）。

### 1. Apache-2.0（7 个包）

- cpal 0.18.2
- flacenc 0.5.1
- gethostname 1.1.0
- handy-cpal 0.18.2
- hf-hub 0.5.0
- hound 3.5.1
- ring 0.17.14（src/polyfill/once_cell/LICENSE-APACHE）

~~~text
                              Apache License
                        Version 2.0, January 2004
                     http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.

   "License" shall mean the terms and conditions for use, reproduction,
   and distribution as defined by Sections 1 through 9 of this document.

   "Licensor" shall mean the copyright owner or entity authorized by
   the copyright owner that is granting the License.

   "Legal Entity" shall mean the union of the acting entity and all
   other entities that control, are controlled by, or are under common
   control with that entity. For the purposes of this definition,
   "control" means (i) the power, direct or indirect, to cause the
   direction or management of such entity, whether by contract or
   otherwise, or (ii) ownership of fifty percent (50%) or more of the
   outstanding shares, or (iii) beneficial ownership of such entity.

   "You" (or "Your") shall mean an individual or Legal Entity
   exercising permissions granted by this License.

   "Source" form shall mean the preferred form for making modifications,
   including but not limited to software source code, documentation
   source, and configuration files.

   "Object" form shall mean any form resulting from mechanical
   transformation or translation of a Source form, including but
   not limited to compiled object code, generated documentation,
   and conversions to other media types.

   "Work" shall mean the work of authorship, whether in Source or
   Object form, made available under the License, as indicated by a
   copyright notice that is included in or attached to the work
   (an example is provided in the Appendix below).

   "Derivative Works" shall mean any work, whether in Source or Object
   form, that is based on (or derived from) the Work and for which the
   editorial revisions, annotations, elaborations, or other modifications
   represent, as a whole, an original work of authorship. For the purposes
   of this License, Derivative Works shall not include works that remain
   separable from, or merely link (or bind by name) to the interfaces of,
   the Work and Derivative Works thereof.

   "Contribution" shall mean any work of authorship, including
   the original version of the Work and any modifications or additions
   to that Work or Derivative Works thereof, that is intentionally
   submitted to Licensor for inclusion in the Work by the copyright owner
   or by an individual or Legal Entity authorized to submit on behalf of
   the copyright owner. For the purposes of this definition, "submitted"
   means any form of electronic, verbal, or written communication sent
   to the Licensor or its representatives, including but not limited to
   communication on electronic mailing lists, source code control systems,
   and issue tracking systems that are managed by, or on behalf of, the
   Licensor for the purpose of discussing and improving the Work, but
   excluding communication that is conspicuously marked or otherwise
   designated in writing by the copyright owner as "Not a Contribution."

   "Contributor" shall mean Licensor and any individual or Legal Entity
   on behalf of whom a Contribution has been received by Licensor and
   subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   copyright license to reproduce, prepare Derivative Works of,
   publicly display, publicly perform, sublicense, and distribute the
   Work and such Derivative Works in Source or Object form.

3. Grant of Patent License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   (except as stated in this section) patent license to make, have made,
   use, offer to sell, sell, import, and otherwise transfer the Work,
   where such license applies only to those patent claims licensable
   by such Contributor that are necessarily infringed by their
   Contribution(s) alone or by combination of their Contribution(s)
   with the Work to which such Contribution(s) was submitted. If You
   institute patent litigation against any entity (including a
   cross-claim or counterclaim in a lawsuit) alleging that the Work
   or a Contribution incorporated within the Work constitutes direct
   or contributory patent infringement, then any patent licenses
   granted to You under this License for that Work shall terminate
   as of the date such litigation is filed.

4. Redistribution. You may reproduce and distribute copies of the
   Work or Derivative Works thereof in any medium, with or without
   modifications, and in Source or Object form, provided that You
   meet the following conditions:

   (a) You must give any other recipients of the Work or
       Derivative Works a copy of this License; and

   (b) You must cause any modified files to carry prominent notices
       stating that You changed the files; and

   (c) You must retain, in the Source form of any Derivative Works
       that You distribute, all copyright, patent, trademark, and
       attribution notices from the Source form of the Work,
       excluding those notices that do not pertain to any part of
       the Derivative Works; and

   (d) If the Work includes a "NOTICE" text file as part of its
       distribution, then any Derivative Works that You distribute must
       include a readable copy of the attribution notices contained
       within such NOTICE file, excluding those notices that do not
       pertain to any part of the Derivative Works, in at least one
       of the following places: within a NOTICE text file distributed
       as part of the Derivative Works; within the Source form or
       documentation, if provided along with the Derivative Works; or,
       within a display generated by the Derivative Works, if and
       wherever such third-party notices normally appear. The contents
       of the NOTICE file are for informational purposes only and
       do not modify the License. You may add Your own attribution
       notices within Derivative Works that You distribute, alongside
       or as an addendum to the NOTICE text from the Work, provided
       that such additional attribution notices cannot be construed
       as modifying the License.

   You may add Your own copyright statement to Your modifications and
   may provide additional or different license terms and conditions
   for use, reproduction, or distribution of Your modifications, or
   for any such Derivative Works as a whole, provided Your use,
   reproduction, and distribution of the Work otherwise complies with
   the conditions stated in this License.

5. Submission of Contributions. Unless You explicitly state otherwise,
   any Contribution intentionally submitted for inclusion in the Work
   by You to the Licensor shall be under the terms and conditions of
   this License, without any additional terms or conditions.
   Notwithstanding the above, nothing herein shall supersede or modify
   the terms of any separate license agreement you may have executed
   with Licensor regarding such Contributions.

6. Trademarks. This License does not grant permission to use the trade
   names, trademarks, service marks, or product names of the Licensor,
   except as required for reasonable and customary use in describing the
   origin of the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or
   agreed to in writing, Licensor provides the Work (and each
   Contributor provides its Contributions) on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
   implied, including, without limitation, any warranties or conditions
   of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
   PARTICULAR PURPOSE. You are solely responsible for determining the
   appropriateness of using or redistributing the Work and assume any
   risks associated with Your exercise of permissions under this License.

8. Limitation of Liability. In no event and under no legal theory,
   whether in tort (including negligence), contract, or otherwise,
   unless required by applicable law (such as deliberate and grossly
   negligent acts) or agreed to in writing, shall any Contributor be
   liable to You for damages, including any direct, indirect, special,
   incidental, or consequential damages of any character arising as a
   result of this License or out of the use or inability to use the
   Work (including but not limited to damages for loss of goodwill,
   work stoppage, computer failure or malfunction, or any and all
   other commercial damages or losses), even if such Contributor
   has been advised of the possibility of such damages.

9. Accepting Warranty or Additional Liability. While redistributing
   the Work or Derivative Works thereof, You may choose to offer,
   and charge a fee for, acceptance of support, warranty, indemnity,
   or other liability obligations and/or rights consistent with this
   License. However, in accepting such obligations, You may act only
   on Your own behalf and on Your sole responsibility, not on behalf
   of any other Contributor, and only if You agree to indemnify,
   defend, and hold each Contributor harmless for any liability
   incurred by, or claims asserted against, such Contributor by reason
   of your accepting any such warranty or additional liability.

END OF TERMS AND CONDITIONS

APPENDIX: How to apply the Apache License to your work.

   To apply the Apache License to your work, attach the following
   boilerplate notice, with the fields enclosed by brackets "[]"
   replaced with your own identifying information. (Don't include
   the brackets!)  The text should be enclosed in the appropriate
   comment syntax for the file format. We also recommend that a
   file or class name and description of purpose be included on the
   same "printed page" as the copyright notice for easier
   identification within third-party archives.

Copyright [yyyy] [name of copyright owner]

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

	http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
~~~

### 2. Apache-2.0（3 个包）

- audio-codec-algorithms 0.8.1
- ryu 1.0.23
- sync_wrapper 1.0.2

~~~text
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS
~~~

### 3. Apache-2.0（2 个包）

- moxcms 0.7.11：Copyright 2024 Radzivon Bartoshyk
- pxfm 0.1.27：Copyright 2024 Radzivon Bartoshyk

~~~text
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.


   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
~~~

### 4. Apache-2.0（2 个包）

- dpi 0.1.2
- tao 0.35.3

~~~text
Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "{}"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright {yyyy} {name of copyright owner}

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
~~~

### 5. Apache-2.0（2 个包）

- siphasher 0.3.11：Copyright 2012-2016 The Rust Project Developers.；Copyright 2016-2023 Frank Denis.
- siphasher 1.0.2：Copyright 2012-2016 The Rust Project Developers.；Copyright 2016-2026 Frank Denis.

~~~text
Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
http://www.apache.org/licenses/LICENSE-2.0> or the MIT license
<LICENSE-MIT or http://opensource.org/licenses/MIT>, at your
option.
~~~

### 6. Apache-2.0（1 个包）

- isolang 2.4.0：Copyright 2017 Sebastian Humenda

~~~text
Apache License, Version 2.0


Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

<http://www.apache.org/licenses/LICENSE-2.0>

Unless required by applicable law or agreed to in writing, software distributed
under the License is distributed on an "AS IS" BASIS, WITHOUT WARRANTIES OR
CONDITIONS OF ANY KIND, either express or implied.  See the License for the
specific language governing permissions and limitations under the License.
~~~

### 7. Apache-2.0（1 个包）

- ring 0.17.14（third_party/fiat/LICENSE）：Copyright 2015-2020 the fiat-crypto authors (see the AUTHORS file)

~~~text
The Apache License, Version 2.0 (Apache-2.0)


Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

    http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
~~~

### 8. Apache-2.0 + BSD-3-Clause（1 个包）

- ring 0.17.14：Copyright (c) 2009 The Go Authors. All rights reserved.；Copyright 2015 The Chromium Authors. All rights reserved.

~~~text
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [yyyy] [name of copyright owner]

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.


Licenses for support code
-------------------------

Parts of the TLS test suite are under the Go license. This code is not included
in BoringSSL (i.e. libcrypto and libssl) when compiled, however, so
distributing code linked against BoringSSL does not trigger this license:


Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google Inc. nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.


BoringSSL uses the Chromium test infrastructure to run a continuous build,
trybots etc. The scripts which manage this, and the script for generating build
metadata, are under the Chromium license. Distributing code linked against
BoringSSL does not trigger this license.


Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google Inc. nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
~~~

### 9. Apache-2.0 + CC0-1.0 + MIT + BSD-3-Clause（1 个包）

- crossbeam-channel 0.5.15：COPYRIGHT AND/OR OTHER APPLICABLE LAW. ANY USE OF THE WORK OTHER THAN AS；copyright protection under copyright law or other applicable laws.；Copyright (c) 2009 The Go Authors. All rights reserved.

~~~text
===============================================================================

matching.go
https://creativecommons.org/licenses/by/3.0/legalcode

Creative Commons Legal Code

Attribution 3.0 Unported

    CREATIVE COMMONS CORPORATION IS NOT A LAW FIRM AND DOES NOT PROVIDE
    LEGAL SERVICES. DISTRIBUTION OF THIS LICENSE DOES NOT CREATE AN
    ATTORNEY-CLIENT RELATIONSHIP. CREATIVE COMMONS PROVIDES THIS
    INFORMATION ON AN "AS-IS" BASIS. CREATIVE COMMONS MAKES NO WARRANTIES
    REGARDING THE INFORMATION PROVIDED, AND DISCLAIMS LIABILITY FOR
    DAMAGES RESULTING FROM ITS USE.

License

THE WORK (AS DEFINED BELOW) IS PROVIDED UNDER THE TERMS OF THIS CREATIVE
COMMONS PUBLIC LICENSE ("CCPL" OR "LICENSE"). THE WORK IS PROTECTED BY
AUTHORIZED UNDER THIS LICENSE OR COPYRIGHT LAW IS PROHIBITED.

BY EXERCISING ANY RIGHTS TO THE WORK PROVIDED HERE, YOU ACCEPT AND AGREE
TO BE BOUND BY THE TERMS OF THIS LICENSE. TO THE EXTENT THIS LICENSE MAY
BE CONSIDERED TO BE A CONTRACT, THE LICENSOR GRANTS YOU THE RIGHTS
CONTAINED HERE IN CONSIDERATION OF YOUR ACCEPTANCE OF SUCH TERMS AND
CONDITIONS.

1. Definitions

 a. "Adaptation" means a work based upon the Work, or upon the Work and
    other pre-existing works, such as a translation, adaptation,
    derivative work, arrangement of music or other alterations of a
    literary or artistic work, or phonogram or performance and includes
    cinematographic adaptations or any other form in which the Work may be
    recast, transformed, or adapted including in any form recognizably
    derived from the original, except that a work that constitutes a
    Collection will not be considered an Adaptation for the purpose of
    this License. For the avoidance of doubt, where the Work is a musical
    work, performance or phonogram, the synchronization of the Work in
    timed-relation with a moving image ("synching") will be considered an
    Adaptation for the purpose of this License.
 b. "Collection" means a collection of literary or artistic works, such as
    encyclopedias and anthologies, or performances, phonograms or
    broadcasts, or other works or subject matter other than works listed
    in Section 1(f) below, which, by reason of the selection and
    arrangement of their contents, constitute intellectual creations, in
    which the Work is included in its entirety in unmodified form along
    with one or more other contributions, each constituting separate and
    independent works in themselves, which together are assembled into a
    collective whole. A work that constitutes a Collection will not be
    considered an Adaptation (as defined above) for the purposes of this
    License.
 c. "Distribute" means to make available to the public the original and
    copies of the Work or Adaptation, as appropriate, through sale or
    other transfer of ownership.
 d. "Licensor" means the individual, individuals, entity or entities that
    offer(s) the Work under the terms of this License.
 e. "Original Author" means, in the case of a literary or artistic work,
    the individual, individuals, entity or entities who created the Work
    or if no individual or entity can be identified, the publisher; and in
    addition (i) in the case of a performance the actors, singers,
    musicians, dancers, and other persons who act, sing, deliver, declaim,
    play in, interpret or otherwise perform literary or artistic works or
    expressions of folklore; (ii) in the case of a phonogram the producer
    being the person or legal entity who first fixes the sounds of a
    performance or other sounds; and, (iii) in the case of broadcasts, the
    organization that transmits the broadcast.
 f. "Work" means the literary and/or artistic work offered under the terms
    of this License including without limitation any production in the
    literary, scientific and artistic domain, whatever may be the mode or
    form of its expression including digital form, such as a book,
    pamphlet and other writing; a lecture, address, sermon or other work
    of the same nature; a dramatic or dramatico-musical work; a
    choreographic work or entertainment in dumb show; a musical
    composition with or without words; a cinematographic work to which are
    assimilated works expressed by a process analogous to cinematography;
    a work of drawing, painting, architecture, sculpture, engraving or
    lithography; a photographic work to which are assimilated works
    expressed by a process analogous to photography; a work of applied
    art; an illustration, map, plan, sketch or three-dimensional work
    relative to geography, topography, architecture or science; a
    performance; a broadcast; a phonogram; a compilation of data to the
    extent it is protected as a copyrightable work; or a work performed by
    a variety or circus performer to the extent it is not otherwise
    considered a literary or artistic work.
 g. "You" means an individual or entity exercising rights under this
    License who has not previously violated the terms of this License with
    respect to the Work, or who has received express permission from the
    Licensor to exercise rights under this License despite a previous
    violation.
 h. "Publicly Perform" means to perform public recitations of the Work and
    to communicate to the public those public recitations, by any means or
    process, including by wire or wireless means or public digital
    performances; to make available to the public Works in such a way that
    members of the public may access these Works from a place and at a
    place individually chosen by them; to perform the Work to the public
    by any means or process and the communication to the public of the
    performances of the Work, including by public digital performance; to
    broadcast and rebroadcast the Work by any means including signs,
    sounds or images.
 i. "Reproduce" means to make copies of the Work by any means including
    without limitation by sound or visual recordings and the right of
    fixation and reproducing fixations of the Work, including storage of a
    protected performance or phonogram in digital form or other electronic
    medium.

2. Fair Dealing Rights. Nothing in this License is intended to reduce,
limit, or restrict any uses free from copyright or rights arising from
limitations or exceptions that are provided for in connection with the

3. License Grant. Subject to the terms and conditions of this License,
Licensor hereby grants You a worldwide, royalty-free, non-exclusive,
perpetual (for the duration of the applicable copyright) license to
exercise the rights in the Work as stated below:

 a. to Reproduce the Work, to incorporate the Work into one or more
    Collections, and to Reproduce the Work as incorporated in the
    Collections;
 b. to create and Reproduce Adaptations provided that any such Adaptation,
    including any translation in any medium, takes reasonable steps to
    clearly label, demarcate or otherwise identify that changes were made
    to the original Work. For example, a translation could be marked "The
    original work was translated from English to Spanish," or a
    modification could indicate "The original work has been modified.";
 c. to Distribute and Publicly Perform the Work including as incorporated
    in Collections; and,
 d. to Distribute and Publicly Perform Adaptations.
 e. For the avoidance of doubt:

     i. Non-waivable Compulsory License Schemes. In those jurisdictions in
        which the right to collect royalties through any statutory or
        compulsory licensing scheme cannot be waived, the Licensor
        reserves the exclusive right to collect such royalties for any
        exercise by You of the rights granted under this License;
    ii. Waivable Compulsory License Schemes. In those jurisdictions in
        which the right to collect royalties through any statutory or
        compulsory licensing scheme can be waived, the Licensor waives the
        exclusive right to collect such royalties for any exercise by You
        of the rights granted under this License; and,
   iii. Voluntary License Schemes. The Licensor waives the right to
        collect royalties, whether individually or, in the event that the
        Licensor is a member of a collecting society that administers
        voluntary licensing schemes, via that society, from any exercise
        by You of the rights granted under this License.

The above rights may be exercised in all media and formats whether now
known or hereafter devised. The above rights include the right to make
such modifications as are technically necessary to exercise the rights in
other media and formats. Subject to Section 8(f), all rights not expressly
granted by Licensor are hereby reserved.

4. Restrictions. The license granted in Section 3 above is expressly made
subject to and limited by the following restrictions:

 a. You may Distribute or Publicly Perform the Work only under the terms
    of this License. You must include a copy of, or the Uniform Resource
    Identifier (URI) for, this License with every copy of the Work You
    Distribute or Publicly Perform. You may not offer or impose any terms
    on the Work that restrict the terms of this License or the ability of
    the recipient of the Work to exercise the rights granted to that
    recipient under the terms of the License. You may not sublicense the
    Work. You must keep intact all notices that refer to this License and
    to the disclaimer of warranties with every copy of the Work You
    Distribute or Publicly Perform. When You Distribute or Publicly
    Perform the Work, You may not impose any effective technological
    measures on the Work that restrict the ability of a recipient of the
    Work from You to exercise the rights granted to that recipient under
    the terms of the License. This Section 4(a) applies to the Work as
    incorporated in a Collection, but this does not require the Collection
    apart from the Work itself to be made subject to the terms of this
    License. If You create a Collection, upon notice from any Licensor You
    must, to the extent practicable, remove from the Collection any credit
    as required by Section 4(b), as requested. If You create an
    Adaptation, upon notice from any Licensor You must, to the extent
    practicable, remove from the Adaptation any credit as required by
    Section 4(b), as requested.
 b. If You Distribute, or Publicly Perform the Work or any Adaptations or
    Collections, You must, unless a request has been made pursuant to
    Section 4(a), keep intact all copyright notices for the Work and
    provide, reasonable to the medium or means You are utilizing: (i) the
    name of the Original Author (or pseudonym, if applicable) if supplied,
    and/or if the Original Author and/or Licensor designate another party
    or parties (e.g., a sponsor institute, publishing entity, journal) for
    attribution ("Attribution Parties") in Licensor's copyright notice,
    terms of service or by other reasonable means, the name of such party
    or parties; (ii) the title of the Work if supplied; (iii) to the
    extent reasonably practicable, the URI, if any, that Licensor
    specifies to be associated with the Work, unless such URI does not
    refer to the copyright notice or licensing information for the Work;
    and (iv) , consistent with Section 3(b), in the case of an Adaptation,
    a credit identifying the use of the Work in the Adaptation (e.g.,
    "French translation of the Work by Original Author," or "Screenplay
    based on original Work by Original Author"). The credit required by
    this Section 4 (b) may be implemented in any reasonable manner;
    provided, however, that in the case of a Adaptation or Collection, at
    a minimum such credit will appear, if a credit for all contributing
    authors of the Adaptation or Collection appears, then as part of these
    credits and in a manner at least as prominent as the credits for the
    other contributing authors. For the avoidance of doubt, You may only
    use the credit required by this Section for the purpose of attribution
    in the manner set out above and, by exercising Your rights under this
    License, You may not implicitly or explicitly assert or imply any
    connection with, sponsorship or endorsement by the Original Author,
    Licensor and/or Attribution Parties, as appropriate, of You or Your
    use of the Work, without the separate, express prior written
    permission of the Original Author, Licensor and/or Attribution
    Parties.
 c. Except as otherwise agreed in writing by the Licensor or as may be
    otherwise permitted by applicable law, if You Reproduce, Distribute or
    Publicly Perform the Work either by itself or as part of any
    Adaptations or Collections, You must not distort, mutilate, modify or
    take other derogatory action in relation to the Work which would be
    prejudicial to the Original Author's honor or reputation. Licensor
    agrees that in those jurisdictions (e.g. Japan), in which any exercise
    of the right granted in Section 3(b) of this License (the right to
    make Adaptations) would be deemed to be a distortion, mutilation,
    modification or other derogatory action prejudicial to the Original
    Author's honor and reputation, the Licensor will waive or not assert,
    as appropriate, this Section, to the fullest extent permitted by the
    applicable national law, to enable You to reasonably exercise Your
    right under Section 3(b) of this License (right to make Adaptations)
    but not otherwise.

5. Representations, Warranties and Disclaimer

UNLESS OTHERWISE MUTUALLY AGREED TO BY THE PARTIES IN WRITING, LICENSOR
OFFERS THE WORK AS-IS AND MAKES NO REPRESENTATIONS OR WARRANTIES OF ANY
KIND CONCERNING THE WORK, EXPRESS, IMPLIED, STATUTORY OR OTHERWISE,
INCLUDING, WITHOUT LIMITATION, WARRANTIES OF TITLE, MERCHANTIBILITY,
FITNESS FOR A PARTICULAR PURPOSE, NONINFRINGEMENT, OR THE ABSENCE OF
LATENT OR OTHER DEFECTS, ACCURACY, OR THE PRESENCE OF ABSENCE OF ERRORS,
WHETHER OR NOT DISCOVERABLE. SOME JURISDICTIONS DO NOT ALLOW THE EXCLUSION
OF IMPLIED WARRANTIES, SO SUCH EXCLUSION MAY NOT APPLY TO YOU.

6. Limitation on Liability. EXCEPT TO THE EXTENT REQUIRED BY APPLICABLE
LAW, IN NO EVENT WILL LICENSOR BE LIABLE TO YOU ON ANY LEGAL THEORY FOR
ANY SPECIAL, INCIDENTAL, CONSEQUENTIAL, PUNITIVE OR EXEMPLARY DAMAGES
ARISING OUT OF THIS LICENSE OR THE USE OF THE WORK, EVEN IF LICENSOR HAS
BEEN ADVISED OF THE POSSIBILITY OF SUCH DAMAGES.

7. Termination

 a. This License and the rights granted hereunder will terminate
    automatically upon any breach by You of the terms of this License.
    Individuals or entities who have received Adaptations or Collections
    from You under this License, however, will not have their licenses
    terminated provided such individuals or entities remain in full
    compliance with those licenses. Sections 1, 2, 5, 6, 7, and 8 will
    survive any termination of this License.
 b. Subject to the above terms and conditions, the license granted here is
    perpetual (for the duration of the applicable copyright in the Work).
    Notwithstanding the above, Licensor reserves the right to release the
    Work under different license terms or to stop distributing the Work at
    any time; provided, however that any such election will not serve to
    withdraw this License (or any other license that has been, or is
    required to be, granted under the terms of this License), and this
    License will continue in full force and effect unless terminated as
    stated above.

8. Miscellaneous

 a. Each time You Distribute or Publicly Perform the Work or a Collection,
    the Licensor offers to the recipient a license to the Work on the same
    terms and conditions as the license granted to You under this License.
 b. Each time You Distribute or Publicly Perform an Adaptation, Licensor
    offers to the recipient a license to the original Work on the same
    terms and conditions as the license granted to You under this License.
 c. If any provision of this License is invalid or unenforceable under
    applicable law, it shall not affect the validity or enforceability of
    the remainder of the terms of this License, and without further action
    by the parties to this agreement, such provision shall be reformed to
    the minimum extent necessary to make such provision valid and
    enforceable.
 d. No term or provision of this License shall be deemed waived and no
    breach consented to unless such waiver or consent shall be in writing
    and signed by the party to be charged with such waiver or consent.
 e. This License constitutes the entire agreement between the parties with
    respect to the Work licensed here. There are no understandings,
    agreements or representations with respect to the Work not specified
    here. Licensor shall not be bound by any additional provisions that
    may appear in any communication from You. This License may not be
    modified without the mutual written agreement of the Licensor and You.
 f. The rights granted under, and the subject matter referenced, in this
    License were drafted utilizing the terminology of the Berne Convention
    for the Protection of Literary and Artistic Works (as amended on
    September 28, 1979), the Rome Convention of 1961, the WIPO Copyright
    Treaty of 1996, the WIPO Performances and Phonograms Treaty of 1996
    and the Universal Copyright Convention (as revised on July 24, 1971).
    These rights and subject matter take effect in the relevant
    jurisdiction in which the License terms are sought to be enforced
    according to the corresponding provisions of the implementation of
    those treaty provisions in the applicable national law. If the
    standard suite of rights granted under applicable copyright law
    includes additional rights not granted under this License, such
    additional rights are deemed to be included in the License; this
    License is not intended to restrict the license of any rights under
    applicable law.


Creative Commons Notice

    Creative Commons is not a party to this License, and makes no warranty
    whatsoever in connection with the Work. Creative Commons will not be
    liable to You or any party on any legal theory for any damages
    whatsoever, including without limitation any general, special,
    incidental or consequential damages arising in connection to this
    license. Notwithstanding the foregoing two (2) sentences, if Creative
    Commons has expressly identified itself as the Licensor hereunder, it
    shall have all rights and obligations of Licensor.

    Except for the limited purpose of indicating to the public that the
    Work is licensed under the CCPL, Creative Commons does not authorize
    the use by either party of the trademark "Creative Commons" or any
    related trademark or logo of Creative Commons without the prior
    written consent of Creative Commons. Any permitted use will be in
    compliance with Creative Commons' then-current trademark usage
    guidelines, as may be published on its website or otherwise made
    available upon request from time to time. For the avoidance of doubt,
    this trademark restriction does not form part of this License.

    Creative Commons may be contacted at https://creativecommons.org/.

===============================================================================

The Go Programming Language
https://golang.org/LICENSE


Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google Inc. nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

===============================================================================

The Rust Programming Language
https://github.com/rust-lang/rust/blob/master/LICENSE-MIT

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

===============================================================================

The Rust Programming Language
https://github.com/rust-lang/rust/blob/master/LICENSE-APACHE

                              Apache License
                        Version 2.0, January 2004
                     http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.

   "License" shall mean the terms and conditions for use, reproduction,
   and distribution as defined by Sections 1 through 9 of this document.

   "Licensor" shall mean the copyright owner or entity authorized by
   the copyright owner that is granting the License.

   "Legal Entity" shall mean the union of the acting entity and all
   other entities that control, are controlled by, or are under common
   control with that entity. For the purposes of this definition,
   "control" means (i) the power, direct or indirect, to cause the
   direction or management of such entity, whether by contract or
   otherwise, or (ii) ownership of fifty percent (50%) or more of the
   outstanding shares, or (iii) beneficial ownership of such entity.

   "You" (or "Your") shall mean an individual or Legal Entity
   exercising permissions granted by this License.

   "Source" form shall mean the preferred form for making modifications,
   including but not limited to software source code, documentation
   source, and configuration files.

   "Object" form shall mean any form resulting from mechanical
   transformation or translation of a Source form, including but
   not limited to compiled object code, generated documentation,
   and conversions to other media types.

   "Work" shall mean the work of authorship, whether in Source or
   Object form, made available under the License, as indicated by a
   copyright notice that is included in or attached to the work
   (an example is provided in the Appendix below).

   "Derivative Works" shall mean any work, whether in Source or Object
   form, that is based on (or derived from) the Work and for which the
   editorial revisions, annotations, elaborations, or other modifications
   represent, as a whole, an original work of authorship. For the purposes
   of this License, Derivative Works shall not include works that remain
   separable from, or merely link (or bind by name) to the interfaces of,
   the Work and Derivative Works thereof.

   "Contribution" shall mean any work of authorship, including
   the original version of the Work and any modifications or additions
   to that Work or Derivative Works thereof, that is intentionally
   submitted to Licensor for inclusion in the Work by the copyright owner
   or by an individual or Legal Entity authorized to submit on behalf of
   the copyright owner. For the purposes of this definition, "submitted"
   means any form of electronic, verbal, or written communication sent
   to the Licensor or its representatives, including but not limited to
   communication on electronic mailing lists, source code control systems,
   and issue tracking systems that are managed by, or on behalf of, the
   Licensor for the purpose of discussing and improving the Work, but
   excluding communication that is conspicuously marked or otherwise
   designated in writing by the copyright owner as "Not a Contribution."

   "Contributor" shall mean Licensor and any individual or Legal Entity
   on behalf of whom a Contribution has been received by Licensor and
   subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   copyright license to reproduce, prepare Derivative Works of,
   publicly display, publicly perform, sublicense, and distribute the
   Work and such Derivative Works in Source or Object form.

3. Grant of Patent License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   (except as stated in this section) patent license to make, have made,
   use, offer to sell, sell, import, and otherwise transfer the Work,
   where such license applies only to those patent claims licensable
   by such Contributor that are necessarily infringed by their
   Contribution(s) alone or by combination of their Contribution(s)
   with the Work to which such Contribution(s) was submitted. If You
   institute patent litigation against any entity (including a
   cross-claim or counterclaim in a lawsuit) alleging that the Work
   or a Contribution incorporated within the Work constitutes direct
   or contributory patent infringement, then any patent licenses
   granted to You under this License for that Work shall terminate
   as of the date such litigation is filed.

4. Redistribution. You may reproduce and distribute copies of the
   Work or Derivative Works thereof in any medium, with or without
   modifications, and in Source or Object form, provided that You
   meet the following conditions:

   (a) You must give any other recipients of the Work or
       Derivative Works a copy of this License; and

   (b) You must cause any modified files to carry prominent notices
       stating that You changed the files; and

   (c) You must retain, in the Source form of any Derivative Works
       that You distribute, all copyright, patent, trademark, and
       attribution notices from the Source form of the Work,
       excluding those notices that do not pertain to any part of
       the Derivative Works; and

   (d) If the Work includes a "NOTICE" text file as part of its
       distribution, then any Derivative Works that You distribute must
       include a readable copy of the attribution notices contained
       within such NOTICE file, excluding those notices that do not
       pertain to any part of the Derivative Works, in at least one
       of the following places: within a NOTICE text file distributed
       as part of the Derivative Works; within the Source form or
       documentation, if provided along with the Derivative Works; or,
       within a display generated by the Derivative Works, if and
       wherever such third-party notices normally appear. The contents
       of the NOTICE file are for informational purposes only and
       do not modify the License. You may add Your own attribution
       notices within Derivative Works that You distribute, alongside
       or as an addendum to the NOTICE text from the Work, provided
       that such additional attribution notices cannot be construed
       as modifying the License.

   You may add Your own copyright statement to Your modifications and
   may provide additional or different license terms and conditions
   for use, reproduction, or distribution of Your modifications, or
   for any such Derivative Works as a whole, provided Your use,
   reproduction, and distribution of the Work otherwise complies with
   the conditions stated in this License.

5. Submission of Contributions. Unless You explicitly state otherwise,
   any Contribution intentionally submitted for inclusion in the Work
   by You to the Licensor shall be under the terms and conditions of
   this License, without any additional terms or conditions.
   Notwithstanding the above, nothing herein shall supersede or modify
   the terms of any separate license agreement you may have executed
   with Licensor regarding such Contributions.

6. Trademarks. This License does not grant permission to use the trade
   names, trademarks, service marks, or product names of the Licensor,
   except as required for reasonable and customary use in describing the
   origin of the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or
   agreed to in writing, Licensor provides the Work (and each
   Contributor provides its Contributions) on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
   implied, including, without limitation, any warranties or conditions
   of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
   PARTICULAR PURPOSE. You are solely responsible for determining the
   appropriateness of using or redistributing the Work and assume any
   risks associated with Your exercise of permissions under this License.

8. Limitation of Liability. In no event and under no legal theory,
   whether in tort (including negligence), contract, or otherwise,
   unless required by applicable law (such as deliberate and grossly
   negligent acts) or agreed to in writing, shall any Contributor be
   liable to You for damages, including any direct, indirect, special,
   incidental, or consequential damages of any character arising as a
   result of this License or out of the use or inability to use the
   Work (including but not limited to damages for loss of goodwill,
   work stoppage, computer failure or malfunction, or any and all
   other commercial damages or losses), even if such Contributor
   has been advised of the possibility of such damages.

9. Accepting Warranty or Additional Liability. While redistributing
   the Work or Derivative Works thereof, You may choose to offer,
   and charge a fee for, acceptance of support, warranty, indemnity,
   or other liability obligations and/or rights consistent with this
   License. However, in accepting such obligations, You may act only
   on Your own behalf and on Your sole responsibility, not on behalf
   of any other Contributor, and only if You agree to indemnify,
   defend, and hold each Contributor harmless for any liability
   incurred by, or claims asserted against, such Contributor by reason
   of your accepting any such warranty or additional liability.

END OF TERMS AND CONDITIONS

APPENDIX: How to apply the Apache License to your work.

   To apply the Apache License to your work, attach the following
   boilerplate notice, with the fields enclosed by brackets "[]"
   replaced with your own identifying information. (Don't include
   the brackets!)  The text should be enclosed in the appropriate
   comment syntax for the file format. We also recommend that a
   file or class name and description of purpose be included on the
   same "printed page" as the copyright notice for easier
   identification within third-party archives.

Copyright [yyyy] [name of copyright owner]

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

	http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
~~~

### 10. Apache-2.0 + MIT（1 个包）

- chrono 0.4.43：Copyright (c) 2014, Kang Seonghoon.

~~~~~text
Rust-chrono is dual-licensed under The MIT License [1] and
Apache 2.0 License [2]. Copyright (c) 2014--2026, Kang Seonghoon and
contributors.

Nota Bene: This is same as the Rust Project's own license.


[1]: <http://opensource.org/licenses/MIT>, which is reproduced below:

~~~~
The MIT License (MIT)


Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
~~~~


[2]: <http://www.apache.org/licenses/LICENSE-2.0>, which is reproduced below:

~~~~
                              Apache License
                        Version 2.0, January 2004
                     http://www.apache.org/licenses/

TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

1. Definitions.

   "License" shall mean the terms and conditions for use, reproduction,
   and distribution as defined by Sections 1 through 9 of this document.

   "Licensor" shall mean the copyright owner or entity authorized by
   the copyright owner that is granting the License.

   "Legal Entity" shall mean the union of the acting entity and all
   other entities that control, are controlled by, or are under common
   control with that entity. For the purposes of this definition,
   "control" means (i) the power, direct or indirect, to cause the
   direction or management of such entity, whether by contract or
   otherwise, or (ii) ownership of fifty percent (50%) or more of the
   outstanding shares, or (iii) beneficial ownership of such entity.

   "You" (or "Your") shall mean an individual or Legal Entity
   exercising permissions granted by this License.

   "Source" form shall mean the preferred form for making modifications,
   including but not limited to software source code, documentation
   source, and configuration files.

   "Object" form shall mean any form resulting from mechanical
   transformation or translation of a Source form, including but
   not limited to compiled object code, generated documentation,
   and conversions to other media types.

   "Work" shall mean the work of authorship, whether in Source or
   Object form, made available under the License, as indicated by a
   copyright notice that is included in or attached to the work
   (an example is provided in the Appendix below).

   "Derivative Works" shall mean any work, whether in Source or Object
   form, that is based on (or derived from) the Work and for which the
   editorial revisions, annotations, elaborations, or other modifications
   represent, as a whole, an original work of authorship. For the purposes
   of this License, Derivative Works shall not include works that remain
   separable from, or merely link (or bind by name) to the interfaces of,
   the Work and Derivative Works thereof.

   "Contribution" shall mean any work of authorship, including
   the original version of the Work and any modifications or additions
   to that Work or Derivative Works thereof, that is intentionally
   submitted to Licensor for inclusion in the Work by the copyright owner
   or by an individual or Legal Entity authorized to submit on behalf of
   the copyright owner. For the purposes of this definition, "submitted"
   means any form of electronic, verbal, or written communication sent
   to the Licensor or its representatives, including but not limited to
   communication on electronic mailing lists, source code control systems,
   and issue tracking systems that are managed by, or on behalf of, the
   Licensor for the purpose of discussing and improving the Work, but
   excluding communication that is conspicuously marked or otherwise
   designated in writing by the copyright owner as "Not a Contribution."

   "Contributor" shall mean Licensor and any individual or Legal Entity
   on behalf of whom a Contribution has been received by Licensor and
   subsequently incorporated within the Work.

2. Grant of Copyright License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   copyright license to reproduce, prepare Derivative Works of,
   publicly display, publicly perform, sublicense, and distribute the
   Work and such Derivative Works in Source or Object form.

3. Grant of Patent License. Subject to the terms and conditions of
   this License, each Contributor hereby grants to You a perpetual,
   worldwide, non-exclusive, no-charge, royalty-free, irrevocable
   (except as stated in this section) patent license to make, have made,
   use, offer to sell, sell, import, and otherwise transfer the Work,
   where such license applies only to those patent claims licensable
   by such Contributor that are necessarily infringed by their
   Contribution(s) alone or by combination of their Contribution(s)
   with the Work to which such Contribution(s) was submitted. If You
   institute patent litigation against any entity (including a
   cross-claim or counterclaim in a lawsuit) alleging that the Work
   or a Contribution incorporated within the Work constitutes direct
   or contributory patent infringement, then any patent licenses
   granted to You under this License for that Work shall terminate
   as of the date such litigation is filed.

4. Redistribution. You may reproduce and distribute copies of the
   Work or Derivative Works thereof in any medium, with or without
   modifications, and in Source or Object form, provided that You
   meet the following conditions:

   (a) You must give any other recipients of the Work or
       Derivative Works a copy of this License; and

   (b) You must cause any modified files to carry prominent notices
       stating that You changed the files; and

   (c) You must retain, in the Source form of any Derivative Works
       that You distribute, all copyright, patent, trademark, and
       attribution notices from the Source form of the Work,
       excluding those notices that do not pertain to any part of
       the Derivative Works; and

   (d) If the Work includes a "NOTICE" text file as part of its
       distribution, then any Derivative Works that You distribute must
       include a readable copy of the attribution notices contained
       within such NOTICE file, excluding those notices that do not
       pertain to any part of the Derivative Works, in at least one
       of the following places: within a NOTICE text file distributed
       as part of the Derivative Works; within the Source form or
       documentation, if provided along with the Derivative Works; or,
       within a display generated by the Derivative Works, if and
       wherever such third-party notices normally appear. The contents
       of the NOTICE file are for informational purposes only and
       do not modify the License. You may add Your own attribution
       notices within Derivative Works that You distribute, alongside
       or as an addendum to the NOTICE text from the Work, provided
       that such additional attribution notices cannot be construed
       as modifying the License.

   You may add Your own copyright statement to Your modifications and
   may provide additional or different license terms and conditions
   for use, reproduction, or distribution of Your modifications, or
   for any such Derivative Works as a whole, provided Your use,
   reproduction, and distribution of the Work otherwise complies with
   the conditions stated in this License.

5. Submission of Contributions. Unless You explicitly state otherwise,
   any Contribution intentionally submitted for inclusion in the Work
   by You to the Licensor shall be under the terms and conditions of
   this License, without any additional terms or conditions.
   Notwithstanding the above, nothing herein shall supersede or modify
   the terms of any separate license agreement you may have executed
   with Licensor regarding such Contributions.

6. Trademarks. This License does not grant permission to use the trade
   names, trademarks, service marks, or product names of the Licensor,
   except as required for reasonable and customary use in describing the
   origin of the Work and reproducing the content of the NOTICE file.

7. Disclaimer of Warranty. Unless required by applicable law or
   agreed to in writing, Licensor provides the Work (and each
   Contributor provides its Contributions) on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
   implied, including, without limitation, any warranties or conditions
   of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
   PARTICULAR PURPOSE. You are solely responsible for determining the
   appropriateness of using or redistributing the Work and assume any
   risks associated with Your exercise of permissions under this License.

8. Limitation of Liability. In no event and under no legal theory,
   whether in tort (including negligence), contract, or otherwise,
   unless required by applicable law (such as deliberate and grossly
   negligent acts) or agreed to in writing, shall any Contributor be
   liable to You for damages, including any direct, indirect, special,
   incidental, or consequential damages of any character arising as a
   result of this License or out of the use or inability to use the
   Work (including but not limited to damages for loss of goodwill,
   work stoppage, computer failure or malfunction, or any and all
   other commercial damages or losses), even if such Contributor
   has been advised of the possibility of such damages.

9. Accepting Warranty or Additional Liability. While redistributing
   the Work or Derivative Works thereof, You may choose to offer,
   and charge a fee for, acceptance of support, warranty, indemnity,
   or other liability obligations and/or rights consistent with this
   License. However, in accepting such obligations, You may act only
   on Your own behalf and on Your sole responsibility, not on behalf
   of any other Contributor, and only if You agree to indemnify,
   defend, and hold each Contributor harmless for any liability
   incurred by, or claims asserted against, such Contributor by reason
   of your accepting any such warranty or additional liability.

END OF TERMS AND CONDITIONS

APPENDIX: How to apply the Apache License to your work.

   To apply the Apache License to your work, attach the following
   boilerplate notice, with the fields enclosed by brackets "[]"
   replaced with your own identifying information. (Don't include
   the brackets!)  The text should be enclosed in the appropriate
   comment syntax for the file format. We also recommend that a
   file or class name and description of purpose be included on the
   same "printed page" as the copyright notice for easier
   identification within third-party archives.

Copyright [yyyy] [name of copyright owner]

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

	http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
~~~~
~~~~~

### 11. Apache-2.0 + MIT（1 个包）

- atomic-waker 1.1.2：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors

~~~text
===============================================================================


Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

	http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.

===============================================================================


Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
~~~

### 12. BSD-3-Clause（2 个包）

- encoding_rs 0.8.35：Copyright © WHATWG (Apple, Google, Mozilla, Microsoft).
- subtle 2.6.1：Copyright (c) 2016-2017 Isis Agora Lovecruft, Henry de Valence. All rights reserved.；Copyright (c) 2016-2024 Isis Agora Lovecruft. All rights reserved.

~~~text
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
~~~

### 13. BSD-3-Clause（2 个包）

- opusic-sys 0.7.7：Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,
- opusic-sys 0.7.7（opus/COPYING）：Copyright 2001-2023 Xiph.Org, Skype Limited, Octasic,

~~~text
                    Jean-Marc Valin, Timothy B. Terriberry,
                    CSIRO, Gregory Maxwell, Mark Borgerding,
                    Erik de Castro Lopo, Mozilla, Amazon

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions
are met:

- Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.

- Redistributions in binary form must reproduce the above copyright
notice, this list of conditions and the following disclaimer in the
documentation and/or other materials provided with the distribution.

- Neither the name of Internet Society, IETF or IETF Trust, nor the
names of specific contributors, may be used to endorse or promote
products derived from this software without specific prior written
permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
``AS IS'' AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER
OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR
PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

Opus is subject to the royalty-free patent licenses which are
specified at:

Xiph.Org Foundation:
https://datatracker.ietf.org/ipr/1524/

Microsoft Corporation:
https://datatracker.ietf.org/ipr/1914/

Broadcom Corporation:
https://datatracker.ietf.org/ipr/1526/
~~~

### 14. BSD-3-Clause（2 个包）

- alloc-no-stdlib 2.0.4：Copyright (c) 2016 Dropbox, Inc.
- brotli-decompressor 5.0.0：Copyright (c) 2016 Dropbox, Inc.

~~~text
All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
~~~

### 15. BSL-1.0（1 个包）

- error-code 3.3.2

~~~text
Boost Software License - Version 1.0 - August 17th, 2003

Permission is hereby granted, free of charge, to any person or organization
obtaining a copy of the software and accompanying documentation covered by
this license (the "Software") to use, reproduce, display, distribute,
execute, and transmit the Software, and to prepare derivative works of the
Software, and to permit third-parties to whom the Software is furnished to
do so, all subject to the following:

The copyright notices in the Software and this entire statement, including
the above license grant, this restriction and the following disclaimer,
must be included in all copies of the Software, in whole or in part, and
all derivative works of the Software, unless such copies or derivative
works are solely in the form of machine-executable object code generated by
a source language processor.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE, TITLE AND NON-INFRINGEMENT. IN NO EVENT
SHALL THE COPYRIGHT HOLDERS OR ANYONE DISTRIBUTING THE SOFTWARE BE LIABLE
FOR ANY DAMAGES OR OTHER LIABILITY, WHETHER IN CONTRACT, TORT OR OTHERWISE,
ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
~~~

### 16. CC0-1.0（1 个包）

- dunce 1.0.5

~~~text
Creative Commons Legal Code

CC0 1.0 Universal

    CREATIVE COMMONS CORPORATION IS NOT A LAW FIRM AND DOES NOT PROVIDE
    LEGAL SERVICES. DISTRIBUTION OF THIS DOCUMENT DOES NOT CREATE AN
    ATTORNEY-CLIENT RELATIONSHIP. CREATIVE COMMONS PROVIDES THIS
    INFORMATION ON AN "AS-IS" BASIS. CREATIVE COMMONS MAKES NO WARRANTIES
    REGARDING THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS
    PROVIDED HEREUNDER, AND DISCLAIMS LIABILITY FOR DAMAGES RESULTING FROM
    THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS PROVIDED
    HEREUNDER.

Statement of Purpose

The laws of most jurisdictions throughout the world automatically confer
exclusive Copyright and Related Rights (defined below) upon the creator
and subsequent owner(s) (each and all, an "owner") of an original work of
authorship and/or a database (each, a "Work").

Certain owners wish to permanently relinquish those rights to a Work for
the purpose of contributing to a commons of creative, cultural and
scientific works ("Commons") that the public can reliably and without fear
of later claims of infringement build upon, modify, incorporate in other
works, reuse and redistribute as freely as possible in any form whatsoever
and for any purposes, including without limitation commercial purposes.
These owners may contribute to the Commons to promote the ideal of a free
culture and the further production of creative, cultural and scientific
works, or to gain reputation or greater distribution for their Work in
part through the use and efforts of others.

For these and/or other purposes and motivations, and without any
expectation of additional consideration or compensation, the person
associating CC0 with a Work (the "Affirmer"), to the extent that he or she
is an owner of Copyright and Related Rights in the Work, voluntarily
elects to apply CC0 to the Work and publicly distribute the Work under its
terms, with knowledge of his or her Copyright and Related Rights in the
Work and the meaning and intended legal effect of CC0 on those rights.

1. Copyright and Related Rights. A Work made available under CC0 may be
protected by copyright and related or neighboring rights ("Copyright and
Related Rights"). Copyright and Related Rights include, but are not
limited to, the following:

  i. the right to reproduce, adapt, distribute, perform, display,
     communicate, and translate a Work;
 ii. moral rights retained by the original author(s) and/or performer(s);
iii. publicity and privacy rights pertaining to a person's image or
     likeness depicted in a Work;
 iv. rights protecting against unfair competition in regards to a Work,
     subject to the limitations in paragraph 4(a), below;
  v. rights protecting the extraction, dissemination, use and reuse of data
     in a Work;
 vi. database rights (such as those arising under Directive 96/9/EC of the
     European Parliament and of the Council of 11 March 1996 on the legal
     protection of databases, and under any national implementation
     thereof, including any amended or successor version of such
     directive); and
vii. other similar, equivalent or corresponding rights throughout the
     world based on applicable law or treaty, and any national
     implementations thereof.

2. Waiver. To the greatest extent permitted by, but not in contravention
of, applicable law, Affirmer hereby overtly, fully, permanently,
irrevocably and unconditionally waives, abandons, and surrenders all of
Affirmer's Copyright and Related Rights and associated claims and causes
of action, whether now known or unknown (including existing as well as
future claims and causes of action), in the Work (i) in all territories
worldwide, (ii) for the maximum duration provided by applicable law or
treaty (including future time extensions), (iii) in any current or future
medium and for any number of copies, and (iv) for any purpose whatsoever,
including without limitation commercial, advertising or promotional
purposes (the "Waiver"). Affirmer makes the Waiver for the benefit of each
member of the public at large and to the detriment of Affirmer's heirs and
successors, fully intending that such Waiver shall not be subject to
revocation, rescission, cancellation, termination, or any other legal or
equitable action to disrupt the quiet enjoyment of the Work by the public
as contemplated by Affirmer's express Statement of Purpose.

3. Public License Fallback. Should any part of the Waiver for any reason
be judged legally invalid or ineffective under applicable law, then the
Waiver shall be preserved to the maximum extent permitted taking into
account Affirmer's express Statement of Purpose. In addition, to the
extent the Waiver is so judged Affirmer hereby grants to each affected
person a royalty-free, non transferable, non sublicensable, non exclusive,
irrevocable and unconditional license to exercise Affirmer's Copyright and
Related Rights in the Work (i) in all territories worldwide, (ii) for the
maximum duration provided by applicable law or treaty (including future
time extensions), (iii) in any current or future medium and for any number
of copies, and (iv) for any purpose whatsoever, including without
limitation commercial, advertising or promotional purposes (the
"License"). The License shall be deemed effective as of the date CC0 was
applied by Affirmer to the Work. Should any part of the License for any
reason be judged legally invalid or ineffective under applicable law, such
partial invalidity or ineffectiveness shall not invalidate the remainder
of the License, and in such case Affirmer hereby affirms that he or she
will not (i) exercise any of his or her remaining Copyright and Related
Rights in the Work or (ii) assert any associated claims and causes of
action with respect to the Work, in either case contrary to Affirmer's
express Statement of Purpose.

4. Limitations and Disclaimers.

 a. No trademark or patent rights held by Affirmer are waived, abandoned,
    surrendered, licensed or otherwise affected by this document.
 b. Affirmer offers the Work as-is and makes no representations or
    warranties of any kind concerning the Work, express, implied,
    statutory or otherwise, including without limitation warranties of
    title, merchantability, fitness for a particular purpose, non
    infringement, or the absence of latent or other defects, accuracy, or
    the present or absence of errors, whether or not discoverable, all to
    the greatest extent permissible under applicable law.
 c. Affirmer disclaims responsibility for clearing rights of other persons
    that may apply to the Work or any use thereof, including without
    limitation any person's Copyright and Related Rights in the Work.
    Further, Affirmer disclaims responsibility for obtaining any necessary
    consents, permissions or other rights required for any use of the
    Work.
 d. Affirmer understands and acknowledges that Creative Commons is not a
    party to this document and has no duty or obligation with respect to
    this CC0 or use of the Work.
~~~

### 17. CDLA-Permissive-2.0（2 个包）

- webpki-root-certs 1.0.6
- webpki-roots 1.0.8

~~~text
# Community Data License Agreement - Permissive - Version 2.0

This is the Community Data License Agreement - Permissive, Version
2.0 (the "agreement"). Data Provider(s) and Data Recipient(s) agree
as follows:

## 1. Provision of the Data

1.1. A Data Recipient may use, modify, and share the Data made
available by Data Provider(s) under this agreement if that Data
Recipient follows the terms of this agreement.

1.2. This agreement does not impose any restriction on a Data
Recipient's use, modification, or sharing of any portions of the
Data that are in the public domain or that may be used, modified,
or shared under any other legal exception or limitation.

## 2. Conditions for Sharing Data

2.1. A Data Recipient may share Data, with or without modifications, so
long as the Data Recipient makes available the text of this agreement
with the shared Data.

## 3. No Restrictions on Results

3.1. This agreement does not impose any restriction or obligations
with respect to the use, modification, or sharing of Results.

## 4. No Warranty; Limitation of Liability

4.1. All Data Recipients receive the Data subject to the following
terms:

THE DATA IS PROVIDED ON AN "AS IS" BASIS, WITHOUT REPRESENTATIONS,
WARRANTIES OR CONDITIONS OF ANY KIND, EITHER EXPRESS OR IMPLIED
INCLUDING, WITHOUT LIMITATION, ANY WARRANTIES OR CONDITIONS OF TITLE,
NON-INFRINGEMENT, MERCHANTABILITY OR FITNESS FOR A PARTICULAR PURPOSE.

NO DATA PROVIDER SHALL HAVE ANY LIABILITY FOR ANY DIRECT, INDIRECT,
INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING
WITHOUT LIMITATION LOST PROFITS), HOWEVER CAUSED AND ON ANY THEORY OF
LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING
NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE DATA OR RESULTS,
EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGES.

## 5. Definitions

5.1. "Data" means the material received by a Data Recipient under
this agreement.

5.2. "Data Provider" means any person who is the source of Data
provided under this agreement and in reliance on a Data Recipient's
agreement to its terms.

5.3. "Data Recipient" means any person who receives Data directly
or indirectly from a Data Provider and agrees to the terms of this
agreement.

5.4. "Results" means any outcome obtained by computational analysis
of Data, including for example machine learning models and models'
insights.
~~~

### 18. ISC（1 个包）

- ring 0.17.14：Copyright 2015-2025 Brian Smith.

~~~text
Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY
SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION
OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN
CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
~~~

### 19. ISC（1 个包）

- rustls-webpki 0.103.16：Copyright 2015 Brian Smith.

~~~text
Except as otherwise noted, this project is licensed under the following
(ISC-style) terms:


Permission to use, copy, modify, and/or distribute this software for any
purpose with or without fee is hereby granted, provided that the above
copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHORS DISCLAIM ALL WARRANTIES
WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHORS BE LIABLE FOR
ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

The files under third-party/chromium are licensed as described in
third-party/chromium/LICENSE.
~~~

### 20. ISC（1 个包）

- untrusted 0.9.0：Copyright 2015-2016 Brian Smith.

~~~text
//
// Permission to use, copy, modify, and/or distribute this software for any
// purpose with or without fee is hereby granted, provided that the above
// copyright notice and this permission notice appear in all copies.
//
// THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHORS DISCLAIM ALL WARRANTIES
// WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
// MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHORS BE LIABLE FOR
// ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
// WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
// ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
// OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.
~~~

### 21. MIT（456 个包）

- adler2 2.0.1
- aead 0.5.2：Copyright (c) 2019 The RustCrypto Project Developers；Copyright (c) 2019 MobileCoin, LLC
- ahash 0.8.12：Copyright (c) 2018 Tom Kaitchuck
- aho-corasick 1.1.4：Copyright (c) 2015 Andrew Gallant
- allocator-api2 0.2.21
- anstream 0.6.21：Copyright (c) Individual contributors
- anstyle 1.0.14：Copyright (c) Individual contributors
- anstyle-parse 0.2.7：Copyright (c) Individual contributors
- anstyle-query 1.1.5：Copyright (c) Individual contributors
- anstyle-wincon 3.0.11：Copyright (c) Individual contributors
- anyhow 1.0.102
- anyhow 1.0.105
- arboard 3.6.1：Copyright (c) 2022 The Arboard contributors
- arrayvec 0.7.6：Copyright (c) Ulrik Sverdrup "bluss" 2015-2023
- async-compression 0.4.43：Copyright (c) 2018 the rustasync developers
- async-trait 0.1.92
- atomic-waker 1.1.2
- audioadapter 5.0.0：Copyright (c) 2026 Henrik Enquist
- audioadapter-buffers 5.2.0：Copyright (c) 2026 Henrik Enquist
- audioadapter-sample 5.2.0：Copyright (c) 2026 Henrik Enquist
- auto-launch 0.5.0：Copyright (c) 2022 zzzgydi
- base64 0.21.7：Copyright (c) 2015 Alice Maz
- base64 0.22.1：Copyright (c) 2015 Alice Maz
- base64ct 1.8.3：Copyright (c) 2014 Steve "Sc00bz" Thomas (steve at tobtu dot com)；Copyright (c) 2021-2025 The RustCrypto Project Developers
- bincode 2.0.1：Copyright (c) 2014 Ty Overby
- bincode_derive 2.0.1：Copyright (c) 2014 Ty Overby
- bit-set 0.8.0：Copyright (c) 2023 The Rust Project Developers
- bit-vec 0.8.0：Copyright (c) 2023 The Rust Project Developers
- bitflags 1.3.2：Copyright (c) 2014 The Rust Project Developers
- bitflags 2.11.0：Copyright (c) 2014 The Rust Project Developers
- bitflags 2.13.2：Copyright (c) 2014 The Rust Project Developers
- block-buffer 0.10.4：Copyright (c) 2018-2019 The RustCrypto Project Developers
- brotli 8.0.2：Copyright (c) 2009, 2010, 2013-2016 by the Brotli Authors.
- byte-unit 5.2.0：Copyright (c) 2023 magiclen.org (Ron Li)
- bytecount 0.6.9：Copyright (c) 2017 The bytecount Developers
- byteorder 1.5.0：Copyright (c) 2015 Andrew Gallant
- byteorder 1.5.1：Copyright (c) 2015 Andrew Gallant
- byteorder-lite 0.1.0：Copyright (c) 2015 Andrew Gallant
- bytes 1.11.1：Copyright (c) 2018 Carl Lerche
- bytes 1.12.2：Copyright (c) 2018 Carl Lerche
- camino 1.2.2
- camino 1.2.6
- cargo_metadata 0.19.2
- cargo_metadata 0.23.1
- cargo-platform 0.1.9
- cargo-platform 0.3.3
- cfb 0.7.3：Copyright (c) 2017 Matthew D. Steele
- cfg-if 1.0.4：Copyright (c) 2014 Alex Crichton
- cfg-if 1.0.5：Copyright (c) 2014 Alex Crichton
- chacha20 0.9.1：Copyright (c) 2019-2023 The RustCrypto Project Developers
- chacha20poly1305 0.10.1：Copyright (c) 2019 The RustCrypto Project Developers
- cipher 0.4.4：Copyright (c) 2016-2020 RustCrypto Developers
- clap 4.5.60：Copyright (c) Individual contributors
- clap_builder 4.5.60：Copyright (c) Individual contributors
- clap_derive 4.5.55：Copyright (c) Individual contributors
- clap_lex 1.1.0：Copyright (c) Individual contributors
- cocoa 0.24.1：Copyright (c) 2012-2013 Mozilla Foundation
- cocoa-foundation 0.1.2：Copyright (c) 2012-2013 Mozilla Foundation
- colorchoice 1.0.5：Copyright (c) Individual contributors
- compression-codecs 0.4.38：Copyright (c) 2018 the rustasync developers
- compression-core 0.4.32：Copyright (c) 2018 the rustasync developers
- console 0.16.3：Copyright (c) 2017 Armin Ronacher <armin.ronacher@active-4.com>
- cookie 0.18.1：Copyright (c) 2017 Sergio Benitez；Copyright (c) 2014 Alex Crichton
- core-foundation 0.10.1：Copyright (c) 2012-2013 Mozilla Foundation
- core-foundation 0.9.4：Copyright (c) 2012-2013 Mozilla Foundation
- core-foundation-sys 0.8.7：Copyright (c) 2012-2013 Mozilla Foundation
- core-graphics 0.22.3：Copyright (c) 2012-2013 Mozilla Foundation
- core-graphics 0.25.0：Copyright (c) 2012-2013 Mozilla Foundation
- core-graphics-types 0.1.3：Copyright (c) 2012-2013 Mozilla Foundation
- core-graphics-types 0.2.0：Copyright (c) 2012-2013 Mozilla Foundation
- coreaudio-rs 0.14.2：Copyright (c) 2015
- cpufeatures 0.2.17：Copyright (c) 2020-2025 The RustCrypto Project Developers
- crc 3.4.0：Copyright (c) 2017 crc-rs Developers
- crc-catalog 2.5.0：Copyright (c) 2019 Akhil Velagapudi
- crc32fast 1.5.0：Copyright (c) 2018 Sam Rijs, Alex Crichton and contributors
- crossbeam-channel 0.5.15：Copyright (c) 2019 The Crossbeam Project Developers
- crossbeam-utils 0.8.21：Copyright (c) 2019 The Crossbeam Project Developers
- crypto-common 0.1.7：Copyright (c) 2021 RustCrypto Developers
- ctor 0.8.0
- ctor-proc-macro 0.0.7
- darling 0.21.3：Copyright (c) 2017 Ted Driggs
- darling_core 0.21.3：Copyright (c) 2017 Ted Driggs
- darling_macro 0.21.3：Copyright (c) 2017 Ted Driggs
- der 0.7.10：Copyright (c) 2020-2023 The RustCrypto Project Developers
- deranged 0.5.7：Copyright (c) 2024 Jacob Pratt et al.
- derive_more 0.99.20：Copyright (c) 2016 Jelte Fennema
- derive_more 2.1.1：Copyright (c) 2016 Jelte Fennema
- derive_more-impl 2.1.1：Copyright (c) 2016 Jelte Fennema
- digest 0.10.7：Copyright (c) 2017 Artyom Pavlov
- dirs 4.0.0：Copyright (c) 2018-2019 dirs-rs contributors
- dirs 6.0.0：Copyright (c) 2018-2019 dirs-rs contributors
- dirs-sys 0.3.7：Copyright (c) 2018-2019 dirs-rs contributors
- dirs-sys 0.5.0：Copyright (c) 2018-2019 dirs-rs contributors
- displaydoc 0.2.5
- dtoa 1.0.11
- dyn-clone 1.0.20
- embed_plist 1.2.2：Copyright (c) 2020 Nikolai Vazquez
- encoding_rs 0.8.35：Copyright Mozilla Foundation
- enigo 0.6.1：Copyright (c) 2017 pythoneer
- env_filter 0.1.4：Copyright (c) Individual contributors
- equivalent 1.0.2：Copyright (c) 2016--2023
- equivalent 1.0.3：Copyright (c) 2016--2023
- erased-serde 0.4.9
- errno 0.3.14：Copyright (c) 2014 Chris Wong
- errno 0.3.15：Copyright (c) 2014 Chris Wong
- extended 0.1.0：Copyright 2022 Dietrich Epp
- fallible-iterator 0.3.0：Copyright (c) 2015 The rust-openssl-verify Developers
- fallible-streaming-iterator 0.1.9：Copyright (c) 2016 The fallible-streaming-iterator Developers
- fastrand 2.3.0
- fastrand 2.5.0
- fdeflate 0.3.7
- fern 0.7.1：Copyright (c) 2014-2017 David Ross
- filetime 0.2.27：Copyright (c) 2014 Alex Crichton
- flate2 1.1.9：Copyright (c) 2014-2026 Alex Crichton
- fnv 1.0.7：Copyright (c) 2017 Contributors
- foreign-types 0.3.2：Copyright (c) 2017 The foreign-types Developers
- foreign-types 0.5.0：Copyright (c) 2017 The foreign-types Developers
- foreign-types-macros 0.2.3：Copyright (c) 2017 The foreign-types Developers
- foreign-types-shared 0.1.1：Copyright (c) 2017 The foreign-types Developers
- foreign-types-shared 0.3.1：Copyright (c) 2017 The foreign-types Developers
- form_urlencoded 1.2.2：Copyright (c) 2013-2016 The rust-url developers
- fs-err 3.3.2
- fst 0.4.7：Copyright (c) 2015 Andrew Gallant
- futf 0.1.5：Copyright (c) 2015 Keegan McAllister
- futures 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-channel 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-core 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-executor 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-io 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-macro 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-sink 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-task 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- futures-util 0.3.32：Copyright (c) 2016 Alex Crichton；Copyright (c) 2017 The Tokio Authors
- generic-array 0.14.7：Copyright (c) 2015 Bartłomiej Kamiński
- getrandom 0.2.17：Copyright (c) 2018-2024 The rust-random Project Developers；Copyright (c) 2014 The Rust Project Developers
- getrandom 0.3.4：Copyright (c) 2018-2025 The rust-random Project Developers；Copyright (c) 2014 The Rust Project Developers
- getrandom 0.4.1：Copyright (c) 2018-2026 The rust-random Project Developers；Copyright (c) 2014 The Rust Project Developers
- getrandom 0.4.3：Copyright (c) 2018-2026 The rust-random Project Developers；Copyright (c) 2014 The Rust Project Developers
- glob 0.3.3：Copyright (c) 2014 The Rust Project Developers
- global-hotkey 0.8.0：Copyright (c) 2022-2022 Tauri Programme within The Commons Conservancy
- h2 0.4.13：Copyright (c) 2017 h2 authors
- half 2.7.1
- handy-keys 0.3.5：Copyright (c) 2026 handy-computer
- handy-recorder 0.1.1：Copyright (c) 2026 handy-computer
- hash32 0.3.1：Copyright (c) 2018 Jorge Aparicio
- hashbrown 0.12.3：Copyright (c) 2016 Amanieu d'Antras
- hashbrown 0.14.5：Copyright (c) 2016 Amanieu d'Antras
- hashbrown 0.15.5：Copyright (c) 2016 Amanieu d'Antras
- hashbrown 0.16.1：Copyright (c) 2016 Amanieu d'Antras
- hashbrown 0.17.2：Copyright (c) 2016 Amanieu d'Antras
- heapless 0.8.0：Copyright (c) 2017 Jorge Aparicio
- heck 0.4.1：Copyright (c) 2015 The Rust Project Developers
- heck 0.5.0：Copyright (c) 2015 The Rust Project Developers
- hkdf 0.12.4：Copyright (c) 2015-2018 Vlad Filippov；Copyright (c) 2018-2021 RustCrypto Developers
- hmac 0.12.1：Copyright (c) 2017 Artyom Pavlov
- html5ever 0.29.1：Copyright (c) 2014 The html5ever Project Developers
- html5ever 0.38.0：Copyright (c) 2014 The html5ever Project Developers
- http 1.4.0：Copyright (c) 2017 http-rs authors
- http-body 1.0.1：Copyright (c) 2019-2024 Sean McArthur & Hyper Contributors
- http-body-util 0.1.3：Copyright (c) 2019-2025 Sean McArthur & Hyper Contributors
- http-range 0.1.5：Copyright (c) 2016 Luka Zakrajšek
- httparse 1.10.1：Copyright (c) 2015-2025 Sean McArthur
- hyper 1.8.1：Copyright (c) 2014-2025 Sean McArthur
- hyper-rustls 0.27.7：Copyright (c) 2016 Joseph Birr-Pixton <jpixton@gmail.com>
- hyper-tls 0.6.0：Copyright (c) 2017 Sean McArthur
- hyper-util 0.1.20：Copyright (c) 2023-2025 Sean McArthur
- iana-time-zone 0.1.65：Copyright (c) 2020 Andrew D. Straw
- ico 0.5.0：Copyright (c) 2018 Matthew D. Steele
- ident_case 1.0.1
- idna 1.1.0：Copyright (c) 2013-2025 The rust-url developers
- idna_adapter 1.2.1：Copyright (c) The rust-url developers
- image 0.25.9
- indexmap 1.9.3：Copyright (c) 2016--2017
- indexmap 2.13.0：Copyright (c) 2016--2017
- indexmap 2.14.2：Copyright (c) 2016--2017
- indicatif 0.18.4：Copyright (c) 2017 Armin Ronacher <armin.ronacher@active-4.com>
- infer 0.19.0：Copyright (c) 2019 Bojan
- inout 0.1.4：Copyright (c) 2022 The RustCrypto Project Developers；Copyright (c) 2022 Artyom Pavlov
- ipnet 2.11.0：Copyright 2017 Juniper Networks, Inc.
- iri-string 0.7.10：Copyright 2019-2024 YOSHIOKA Takuma
- is_terminal_polyfill 1.70.2：Copyright (c) Individual contributors
- itoa 1.0.17
- itoa 1.0.19
- json-patch 3.0.1：Copyright (c) 2017 Ivan Dubrov
- jsonptr 0.6.3：Copyright (c) 2022 Chance Dinkins
- keyboard-types 0.7.0：Copyright (c) 2017 Pyfisch
- keyring 3.6.3：Copyright (c) 2016 keyring Developers
- kuchikiki 0.8.8-speedreader
- lazy_static 1.5.0：Copyright (c) 2010 The Rust Project Developers
- libc 0.2.182：Copyright (c) The Rust Project Developers
- libc 0.2.191：Copyright (c) The Rust Project Developers
- libsqlite3-sys 0.35.0：Copyright (c) 2014 The rusqlite developers
- lock_api 0.4.14：Copyright (c) 2016 The Rust Project Developers
- log 0.4.29：Copyright (c) 2014 The Rust Project Developers
- log 0.4.35：Copyright (c) 2014 The Rust Project Developers
- mach2 0.6.0：Copyright (c) 2019 Nick Fitzgerald, 2021 Yuki Okushi
- markup5ever 0.14.1：Copyright (c) 2014 The html5ever Project Developers
- markup5ever 0.38.0：Copyright (c) 2014 The html5ever Project Developers
- matches 0.1.10：Copyright (c) 2014-2016 Simon Sapin
- md-5 0.10.6：Copyright (c) 2006-2009 Graydon Hoare；Copyright (c) 2009-2013 Mozilla Foundation；Copyright (c) 2016 Artyom Pavlov
- memchr 2.8.0：Copyright (c) 2015 Andrew Gallant
- memchr 2.8.3：Copyright (c) 2015 Andrew Gallant
- mime 0.3.17：Copyright (c) 2014 Sean McArthur
- miniz_oxide 0.8.9：Copyright 2013-2014 RAD Game Tools and Valve Software；Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC；Copyright (c) 2017 Frommi；Copyright (c) 2017-2024 oyvindln
- miniz_oxide 0.8.9：Copyright 2013-2014 RAD Game Tools and Valve Software；Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC；Copyright (c) 2017 Frommi；Copyright (c) 2017-2024 oyvindln
- mio 1.1.1：Copyright (c) 2014 Carl Lerche and other MIO contributors
- muda 0.19.3：Copyright (c) 2022-2022 Tauri Programme within The Commons Conservancy
- native-tls 0.2.18：Copyright (c) 2016 The rust-native-tls Developers
- natural 0.5.0：Copyright (c) 2014 Christopher Jones
- new_debug_unreachable 1.0.6：Copyright (c) 2015 Jonathan Reem
- nix 0.30.1：Copyright (c) 2015 Carl Lerche + nix-rust Authors
- nodrop 0.1.14：Copyright (c) Ulrik Sverdrup "bluss" 2015-2017
- num_cpus 1.17.0：Copyright (c) 2015-2025 Sean McArthur
- num_threads 0.1.7：Copyright (c) 2021 Jacob Pratt
- num-bigint 0.4.6：Copyright (c) 2014 The Rust Project Developers
- num-complex 0.4.6：Copyright (c) 2014 The Rust Project Developers
- num-conv 0.2.0：Copyright (c) 2023 Jacob Pratt
- num-integer 0.1.46：Copyright (c) 2014 The Rust Project Developers
- num-rational 0.4.2：Copyright (c) 2014 The Rust Project Developers
- num-traits 0.2.19：Copyright (c) 2014 The Rust Project Developers
- objc 0.2.7：Copyright (c) Steven Sheldon
- once_cell 1.21.3
- once_cell 1.21.4
- once_cell_polyfill 1.70.2：Copyright (c) Individual contributors
- opaque-debug 0.3.1：Copyright (c) 2018-2024 The RustCrypto Project Developers
- os_info 3.14.0：Copyright (c) 2017 Stanislav Tkach
- osakit 0.3.1：Copyright (c) 2024 Marat Dulin
- parking_lot 0.12.5：Copyright (c) 2016 The Rust Project Developers
- parking_lot_core 0.9.12：Copyright (c) 2016 The Rust Project Developers
- paste 1.0.15
- pastey 0.1.1
- pathdiff 0.2.3
- pem-rfc7468 0.7.0：Copyright (c) 2021 The RustCrypto Project Developers
- percent-encoding 2.3.2：Copyright (c) 2013-2025 The rust-url developers
- phf 0.11.3：Copyright (c) 2014-2022 Steven Fackler, Yuki Okushi
- phf 0.13.1：Copyright (c) 2014-2022 Steven Fackler, Yuki Okushi
- phf_generator 0.13.1：Copyright (c) 2014-2022 Steven Fackler, Yuki Okushi
- phf_macros 0.13.1：Copyright (c) 2014-2022 Steven Fackler, Yuki Okushi
- phf_shared 0.11.3：Copyright (c) 2014-2022 Steven Fackler, Yuki Okushi
- phf_shared 0.13.1：Copyright (c) 2014-2022 Steven Fackler, Yuki Okushi
- pin-project-lite 0.2.16
- pin-utils 0.1.0：Copyright (c) 2018 The pin-utils authors
- pinyin 0.11.0：Copyright (c) 2016 mozillazg
- plist 1.8.0：Copyright (c) 2015 Edward Barnard
- png 0.17.16：Copyright (c) 2015 nwin
- png 0.18.1：Copyright (c) 2015 nwin
- poly1305 0.8.0：Copyright (c) 2015-2019 RustCrypto Developers
- portable-atomic 1.13.1
- powerfmt 0.2.0：Copyright (c) 2023 Jacob Pratt et al.
- ppv-lite86 0.2.21：Copyright (c) 2019 The CryptoCorrosion Contributors
- precomputed-hash 0.1.1：Copyright (c) 2017 Emilio Cobos Álvarez
- primal-check 0.3.4：Copyright (c) 2014 Huon Wilson
- proc-macro-hack 0.5.20+deprecated：Copyright (c) 2018 David Tolnay
- proc-macro2 1.0.106
- proc-macro2 1.0.107
- qrcode 0.14.1：Copyright (c) 2016 kennytm
- quick-error 2.0.1：Copyright (c) 2015 The quick-error Developers
- quick-xml 0.38.4：Copyright (c) 2016 Johann Tuffe
- quote 1.0.44
- quote 1.0.47
- rand 0.8.5：Copyright 2018 Developers of the Rand project；Copyright (c) 2014 The Rust Project Developers
- rand 0.9.4：Copyright 2018 Developers of the Rand project；Copyright (c) 2014 The Rust Project Developers
- rand_chacha 0.3.1：Copyright 2018 Developers of the Rand project；Copyright (c) 2014 The Rust Project Developers
- rand_chacha 0.9.0：Copyright 2018 Developers of the Rand project；Copyright (c) 2014 The Rust Project Developers
- rand_core 0.6.4：Copyright 2018 Developers of the Rand project；Copyright (c) 2014 The Rust Project Developers
- rand_core 0.9.5：Copyright 2018 Developers of the Rand project；Copyright (c) 2014 The Rust Project Developers
- raw-window-handle 0.6.2：Copyright (c) 2019 Osspial
- rdev 0.5.0-2：Copyright (c) 2020 Nicolas Patry
- regex 1.12.3：Copyright (c) 2014 The Rust Project Developers
- regex-automata 0.4.14：Copyright (c) 2014 The Rust Project Developers
- regex-syntax 0.8.9：Copyright (c) 2014 The Rust Project Developers
- reqwest 0.12.28：Copyright (c) 2016-2025 Sean McArthur
- reqwest 0.13.2：Copyright (c) 2016-2026 Sean McArthur
- rfd 0.16.0：Copyright (c) 2022 Bartłomiej Maryńczak
- rodio 0.23.0：Copyright (c) The Rodio Project Contributors
- rtrb 0.4.0
- rubato 5.0.0：Copyright (c) 2020 Henrik Enquist
- rusqlite 0.37.0：Copyright (c) 2014 The rusqlite developers
- rust_decimal 1.40.0：Copyright (c) 2016 Paul Mason
- rust-stemmers 1.2.0：Copyright (c) 2017 Jakob Demler
- rustc-hash 2.1.3
- rustfft 6.4.1：Copyright (c) 2015 The RustFFT Developers
- rustix 1.1.3
- rustix 1.1.6
- rustls 0.23.46：Copyright (c) 2016 Joseph Birr-Pixton <jpixton@gmail.com>
- rustls-pki-types 1.14.0：Copyright (c) 2023 Dirkjan Ochtman <dirkjan@ochtman.nl>
- rustls-platform-verifier 0.6.2：Copyright (c) 2022 1Password
- rustversion 1.0.22
- rustversion 1.0.23
- same-file 1.0.6：Copyright (c) 2017 Andrew Gallant
- schannel 0.1.28：Copyright (c) 2015 steffengy
- schemars 0.8.22：Copyright (c) 2019 Graham Esau
- schemars_derive 0.8.22：Copyright (c) 2019 Graham Esau
- scopeguard 1.2.0：Copyright (c) 2016-2019 Ulrik Sverdrup "bluss" and scopeguard developers
- security-framework 3.7.0：Copyright (c) 2015 Steven Fackler
- security-framework-sys 2.17.0：Copyright (c) 2015 Steven Fackler
- semver 1.0.27
- semver 1.0.28
- seq-macro 0.3.6
- serde 1.0.228
- serde 1.0.229
- serde_core 1.0.228
- serde_core 1.0.229
- serde_derive 1.0.228
- serde_derive 1.0.229
- serde_derive_internals 0.29.1
- serde_json 1.0.149
- serde_json 1.0.154
- serde_repr 0.1.20
- serde_spanned 1.0.4：Copyright (c) Individual contributors
- serde_spanned 1.1.3：Copyright (c) Individual contributors
- serde_urlencoded 0.7.1：Copyright (c) 2016 Anthony Ramine
- serde_with 3.16.1：Copyright (c) 2015
- serde_with_macros 3.16.1：Copyright (c) 2015
- serde-untagged 0.1.9
- serialize-to-javascript 0.1.2：Copyright (c) 2021 Chip Reed
- serialize-to-javascript-impl 0.1.2：Copyright (c) 2021 Chip Reed
- servo_arc 0.2.0
- servo_arc 0.4.3
- sha2 0.10.9：Copyright (c) 2006-2009 Graydon Hoare；Copyright (c) 2009-2013 Mozilla Foundation；Copyright (c) 2016 Artyom Pavlov
- signal-hook 0.3.18：Copyright (c) 2017 tokio-jsonrpc developers
- signal-hook-registry 1.4.8：Copyright (c) 2017 tokio-jsonrpc developers
- simd-adler32 0.3.8：Copyright (c) [2021] [Marvin Countryman]
- siphasher 1.0.4
- slab 0.4.12：Copyright (c) 2019 Carl Lerche
- smallvec 1.15.1：Copyright (c) 2018 The Servo Project Developers
- smallvec 1.16.6：Copyright (c) 2018 The Servo Project Developers
- socket2 0.6.2：Copyright (c) 2014 Alex Crichton
- socks 0.3.4：Copyright (c) 2015 The rust-socks Developers
- softbuffer 0.4.8：Copyright 2022 Kirill Chibisov
- stable_deref_trait 1.2.1：Copyright (c) 2017 Robert Grosse
- static_assertions 1.1.0：Copyright (c) 2017 Nikolai Vazquez
- strength_reduce 0.2.4：Copyright (c) 2015 The RustFFT Developers
- string_cache 0.8.9：Copyright (c) 2012-2013 Mozilla Foundation
- string_cache 0.9.0：Copyright (c) 2012-2013 Mozilla Foundation
- strsim 0.11.1：Copyright (c) 2015 Danny Guo；Copyright (c) 2016 Titus Wormer <tituswormer@gmail.com>；Copyright (c) 2018 Akash Kurdekar
- strum 0.24.1：Copyright (c) 2019 Peter Glotfelty
- strum_macros 0.24.3：Copyright (c) 2019 Peter Glotfelty
- swift-rs 1.0.7：Copyright (c) 2023 The swift-rs Developers
- symphonia-adapter-libopus 0.2.9：Copyright (c) 2025 Austin Schey
- syn 1.0.109
- syn 2.0.117
- syn 2.0.119
- syn 3.0.10
- synstructure 0.13.2：Copyright 2016 Nika Layzell
- sys-locale 0.3.2：Copyright (c) 2021 1Password
- system-configuration 0.7.0：Copyright (c) 2024 Mullvad VPN AB
- system-configuration-sys 0.6.0：Copyright (c) 2024 Mullvad VPN AB
- tar 0.4.44：Copyright (c) 2014 Alex Crichton
- tauri 2.11.5：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-codegen 2.6.3：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-macros 2.6.3：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-nspanel 2.1.0：Copyright (c) 2023 - Present Victor Aremu
- tauri-plugin-autostart 2.5.1：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-clipboard-manager 2.3.2：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-dialog 2.6.0：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-fs 2.4.5：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-global-shortcut 2.3.2：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-log 2.8.0：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-macos-permissions 2.3.0：Copyright (c) 2024 ayang
- tauri-plugin-opener 2.5.3：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-os 2.3.2：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-process 2.3.1：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-single-instance 2.4.0：Copyright (c) 2017 - Present The Tauri Programme in the Commons Conservancy
- tauri-plugin-store 2.4.2：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-plugin-updater 2.10.1：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-runtime 2.11.3：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-runtime-wry 2.11.4：Copyright (c) 2017 - Present Tauri Apps Contributors
- tauri-utils 2.9.3：Copyright (c) 2017 - Present Tauri Apps Contributors
- tempfile 3.25.0：Copyright (c) 2015 Steven Allen
- tempfile 3.27.0：Copyright (c) 2015 Steven Allen
- tendril 0.4.3：Copyright (c) 2015 Keegan McAllister
- tendril 0.5.1：Copyright (c) 2015 Keegan McAllister
- thiserror 1.0.69
- thiserror 2.0.18
- thiserror 2.0.21
- thiserror-impl 1.0.69
- thiserror-impl 2.0.18
- thiserror-impl 2.0.21
- tiff 0.10.3：Copyright (c) 2018 PistonDevelopers
- time 0.3.47：Copyright (c) Jacob Pratt et al.
- time-core 0.1.8：Copyright (c) Jacob Pratt et al.
- time-macros 0.2.27：Copyright (c) Jacob Pratt et al.
- tokio 1.49.0：Copyright (c) Tokio Contributors
- tokio-macros 2.6.0：Copyright (c) 2019 Yoshua Wuyts；Copyright (c) Tokio Contributors
- tokio-native-tls 0.3.1：Copyright (c) 2019 Tokio Contributors
- tokio-rustls 0.26.4：Copyright (c) 2017 quininer kel
- tokio-util 0.7.18：Copyright (c) Tokio Contributors
- toml 0.9.12+spec-1.1.0：Copyright (c) Individual contributors
- toml 1.2.3+spec-1.1.0：Copyright (c) Individual contributors
- toml_datetime 0.7.5+spec-1.1.0：Copyright (c) Individual contributors
- toml_datetime 1.1.3+spec-1.1.0：Copyright (c) Individual contributors
- toml_parser 1.0.9+spec-1.1.0：Copyright (c) Individual contributors
- toml_parser 1.1.7+spec-1.1.0：Copyright (c) Individual contributors
- toml_writer 1.0.6+spec-1.1.0：Copyright (c) Individual contributors
- toml_writer 1.2.0+spec-1.1.0：Copyright (c) Individual contributors
- tower 0.5.3：Copyright (c) 2019 Tower Contributors
- tower-http 0.6.8：Copyright (c) 2019-2021 Tower Contributors
- tower-layer 0.3.3：Copyright (c) 2019 Tower Contributors
- tower-service 0.3.3：Copyright (c) 2019 Tower Contributors
- tracing 0.1.44：Copyright (c) 2019 Tokio Contributors
- tracing-attributes 0.1.31：Copyright (c) 2019 Tokio Contributors
- tracing-core 0.1.36：Copyright (c) 2019 Tokio Contributors
- transcribe-cpp 0.4.2：Copyright (c) 2026 The transcribe.cpp authors
- transcribe-cpp-sys 0.4.2：Copyright (c) 2026 The transcribe.cpp authors
- transcribe-cpp-sys 0.4.2（bindings/rust/sys/LICENSE）：Copyright (c) 2026 The transcribe.cpp authors
- transcribe-cpp-sys 0.4.2（ggml/LICENSE）：Copyright (c) 2023-2026 The ggml authors
- transcribe-cpp-sys 0.4.2（src/third_party/silero_vad/LICENSE）：Copyright (c) 2020-present Silero Team
- transpose 0.2.3：Copyright (c) 2022 The transpose Developers
- tray-icon 0.24.1：Copyright (c) 2022-2022 Tauri Programme within The Commons Conservancy
- try-lock 0.2.5：Copyright (c) 2018-2023 Sean McArthur；Copyright (c) 2016 Alex Crichton
- typeid 1.0.3
- typenum 1.19.0：Copyright (c) 2014 Paho Lurie-Gregg
- typenum 1.20.1：Copyright (c) 2014 Paho Lurie-Gregg
- unicode-ident 1.0.24
- unicode-ident 1.0.27
- unicode-segmentation 1.12.0：Copyright (c) 2015 The Rust Project Developers
- unicode-segmentation 1.13.3：Copyright (c) 2015 The Rust Project Developers
- unicode-width 0.2.2：Copyright (c) 2015 The Rust Project Developers
- unit-prefix 0.5.2：Copyright (c) 2024 Benjamin Sago, Fabio Valentini
- universal-hash 0.5.1：Copyright (c) 2019-2020 RustCrypto Developers
- unty 0.0.4：Copyright (c) 2023 Bincode
- ureq 3.2.0：Copyright (c) 2019 Martin Algesten
- ureq-proto 0.5.3：Copyright 2022 Martin Algesten
- url 2.5.8：Copyright (c) 2013-2025 The rust-url developers
- urlpattern 0.3.0：Copyright (c) 2021 the Deno authors
- utf-8 0.7.6
- utf8_iter 1.0.4：Copyright Mozilla Foundation
- utf8-width 0.1.8：Copyright (c) 2020 magiclen.org (Ron Li)
- utf8parse 0.2.2：Copyright (c) 2016 Joe Wilm
- uuid 1.21.0：Copyright (c) 2014 The Rust Project Developers；Copyright (c) 2018 Ashley Mannix, Christopher Armstrong, Dylan DPC, Hunar Roop Kahlon
- uuid 1.29.3：Copyright (c) 2014 The Rust Project Developers；Copyright (c) 2018 Ashley Mannix, Christopher Armstrong, Dylan DPC, Hunar Roop Kahlon
- value-bag 1.12.0：Copyright (c) 2020 sval-rs
- virtue 0.0.18：Copyright (c) 2021 Victor Koenders
- visibility 0.1.1：Copyright (c) 2024 Daniel Henry-Mantilla
- walkdir 2.5.0：Copyright (c) 2015 Andrew Gallant
- want 0.3.1：Copyright (c) 2018-2019 Sean McArthur
- web_atoms 0.2.5：Copyright (c) 2014 The html5ever Project Developers
- weezl 0.1.12：Copyright (c) HeroicKatora 2020
- widestring 1.2.1
- winapi 0.3.9：Copyright (c) 2015-2018 The winapi-rs Developers
- winapi-util 0.1.11：Copyright (c) 2017 Andrew Gallant
- window-vibrancy 0.6.0：Copyright (c) 2020-2022 Tauri Programme within The Commons Conservancy
- windowfunctions 0.1.1：Copyright (c) 2025 Henrik Enquist
- winnow 0.7.14
- winnow 1.0.5
- winreg 0.10.1：Copyright (c) 2015 Igor Shaula
- winreg 0.55.0：Copyright (c) 2015 Igor Shaula
- wry 0.55.1：Copyright (c) 2020-2023 Ngo Iok Ui & Tauri Programme within The Commons Conservancy
- xattr 1.6.1：Copyright (c) 2015 Steven Allen
- zerocopy 0.8.39：Copyright 2023 The Fuchsia Authors
- zerocopy-derive 0.8.39：Copyright 2023 The Fuchsia Authors
- zeroize 1.8.2：Copyright (c) 2018-2021 The RustCrypto Project Developers
- zeroize 1.9.2：Copyright (c) 2018-2026 The RustCrypto Project Developers
- zmij 1.0.21
- zmij 1.0.23

~~~text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
~~~

### 22. MIT（36 个包）

- encode_unicode 1.0.0
- windows 0.58.0：Copyright (c) Microsoft Corporation.
- windows 0.61.3：Copyright (c) Microsoft Corporation.
- windows 0.62.2：Copyright (c) Microsoft Corporation.
- windows_x86_64_msvc 0.52.6：Copyright (c) Microsoft Corporation.
- windows_x86_64_msvc 0.53.1：Copyright (c) Microsoft Corporation.
- windows-collections 0.2.0：Copyright (c) Microsoft Corporation.
- windows-collections 0.3.2：Copyright (c) Microsoft Corporation.
- windows-core 0.58.0：Copyright (c) Microsoft Corporation.
- windows-core 0.61.2：Copyright (c) Microsoft Corporation.
- windows-core 0.62.2：Copyright (c) Microsoft Corporation.
- windows-future 0.2.1：Copyright (c) Microsoft Corporation.
- windows-future 0.3.2：Copyright (c) Microsoft Corporation.
- windows-implement 0.58.0：Copyright (c) Microsoft Corporation.
- windows-implement 0.60.2：Copyright (c) Microsoft Corporation.
- windows-interface 0.58.0：Copyright (c) Microsoft Corporation.
- windows-interface 0.59.3：Copyright (c) Microsoft Corporation.
- windows-link 0.1.3：Copyright (c) Microsoft Corporation.
- windows-link 0.2.1：Copyright (c) Microsoft Corporation.
- windows-numerics 0.2.0：Copyright (c) Microsoft Corporation.
- windows-numerics 0.3.1：Copyright (c) Microsoft Corporation.
- windows-registry 0.6.1：Copyright (c) Microsoft Corporation.
- windows-result 0.2.0：Copyright (c) Microsoft Corporation.
- windows-result 0.3.4：Copyright (c) Microsoft Corporation.
- windows-result 0.4.1：Copyright (c) Microsoft Corporation.
- windows-strings 0.1.0：Copyright (c) Microsoft Corporation.
- windows-strings 0.4.2：Copyright (c) Microsoft Corporation.
- windows-strings 0.5.1：Copyright (c) Microsoft Corporation.
- windows-sys 0.59.0：Copyright (c) Microsoft Corporation.
- windows-sys 0.60.2：Copyright (c) Microsoft Corporation.
- windows-sys 0.61.2：Copyright (c) Microsoft Corporation.
- windows-targets 0.52.6：Copyright (c) Microsoft Corporation.
- windows-targets 0.53.5：Copyright (c) Microsoft Corporation.
- windows-threading 0.1.0：Copyright (c) Microsoft Corporation.
- windows-threading 0.2.1：Copyright (c) Microsoft Corporation.
- windows-version 0.1.7：Copyright (c) Microsoft Corporation.

~~~text
    MIT License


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
    SOFTWARE
~~~

### 23. MIT（2 个包）

- enum-map 2.7.3
- enum-map-derive 0.17.0

~~~text
MIT License

Copyright (c) <year> <copyright holders>

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
~~~

### 24. MIT（1 个包）

- hashlink 0.10.0

~~~text
This work is derived in part from the `linked-hash-map` crate, Copyright (c)
2015 The Rust Project Developers

Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
~~~

### 25. MIT（1 个包）

- open 5.3.3：Copyright © `2015` `Sebastian Thiel`

~~~text
The MIT License (MIT)
=====================


Permission is hereby granted, free of charge, to any person
obtaining a copy of this software and associated documentation
files (the “Software”), to deal in the Software without
restriction, including without limitation the rights to use,
copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES
OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR
OTHER DEALINGS IN THE SOFTWARE.
~~~

### 26. MIT（1 个包）

- minisign-verify 0.2.4：Copyright (c) 2019-2025 Frank Denis；Copyright (c) 2006-2009 Graydon Hoare；Copyright (c) 2009-2013 Mozilla Foundation

~~~text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.

--

Code in the src/crypto folder is derived from the rust-crypto project:
https://github.com/DaGenix/rust-crypto

Original ISC license follows:


Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
~~~

### 27. MIT（1 个包）

- transcribe-cpp-sys 0.4.2：Copyright 2026 Fermion Research. Modifications add strict record validation,；Copyright (c) 2023-2026 The ggml authors；Copyright 2013-2014 RAD Game Tools and Valve Software；Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC；Copyright (c) 2020-present Silero Team

~~~~text
# Third-party licenses

transcribe.cpp is MIT-licensed (see [`LICENSE`](LICENSE)). It vendors and links
the third-party components below, each under its own permissive license. The
authoritative license text for each ships in-tree at the path noted; copies are
reproduced here for convenience.

| Component | License | Vendored at | Pin |
|-----------|---------|-------------|-----|
| ggml      | MIT     | [`ggml/LICENSE`](ggml/LICENSE) | see [`ggml/UPSTREAM`](ggml/UPSTREAM) |
| Silero VAD | MIT | [`src/third_party/silero_vad/LICENSE`](src/third_party/silero_vad/LICENSE) | see [`src/third_party/silero_vad/UPSTREAM`](src/third_party/silero_vad/UPSTREAM) |
| miniz     | MIT     | [`src/third_party/miniz/LICENSE`](src/third_party/miniz/LICENSE) | see [`src/third_party/miniz/UPSTREAM`](src/third_party/miniz/UPSTREAM) |

Prebuilt artifacts (the Swift xcframework, the native Python wheels, and the
npm platform packages) carry these same texts alongside the binaries — see each
binding's packaging for the bundled `LICENSE.ggml` / `LICENSE.miniz` / `LICENSE.silero_vad` files.

Conversion-time tooling also includes `scripts/lib/phonon.py`, adapted from
Fermion Research's Apache-2.0 container reader at
`FermionResearch/Phonon-2@7e153e4054c0a10db6d47d6fff5c062d4c77c154`.
pinned artifact handling and F32 conversion. Its license text is
[`scripts/lib/phonon-LICENSE-Apache-2.0.txt`](scripts/lib/phonon-LICENSE-Apache-2.0.txt).
It is not linked into native binaries. Model-weight attribution and licenses
are separate; see [`docs/models/phonon-2.md`](docs/models/phonon-2.md).

---

## ggml

The tensor library underlying transcribe.cpp. Vendored under `ggml/`.

```
MIT License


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
```

---

## miniz

A single-file deflate/inflate (zlib-subset) codec. transcribe.cpp uses it only
for Whisper's temperature-fallback compression-ratio heuristic; it replaces the
previous system-zlib dependency. Vendored under `src/third_party/miniz/`.

miniz is MIT-licensed. (The comment block at the top of the amalgamated
`miniz.c` / `miniz.h` still reads "public domain" — a stale artifact from the
project's pre-relicensing history; upstream's current and authoritative license
is the MIT text below, also shipped at `src/third_party/miniz/LICENSE`.)

```

All Rights Reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

---

## Silero VAD

The offline segmentation in `src/transcribe-vad.cpp` is
translated from `silero_vad/utils_vad.py`, pinned to silero-vad 6.2.3. The
authoritative text is `src/third_party/silero_vad/LICENSE`; native artifacts
include it as `LICENSE.silero_vad`.

```
MIT License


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
```
~~~~

### 28. MIT（1 个包）

- transcribe-cpp-sys 0.4.2（src/third_party/miniz/LICENSE）：Copyright 2013-2014 RAD Game Tools and Valve Software；Copyright 2010-2014 Rich Geldreich and Tenacious Software LLC

~~~text
All Rights Reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
~~~

### 29. MIT（1 个包）

- bytemuck 1.25.0：Copyright (c) 2019 Daniel "Lokathor" Gee.

~~~text
MIT License


Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice (including the next paragraph) shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
~~~

### 30. MIT（1 个包）

- dpi 0.1.2：Copyright (c) 2018 Jorge Aparicio；Copyright © 2005-2020 Rich Felker, et al.；Copyright © 1993,2004 Sun Microsystems or；Copyright © 2003-2011 David Schultz or；Copyright © 2003-2009 Steven G. Kargl or；Copyright © 2003-2009 Bruce D. Evans or；Copyright © 2008 Stephen L. Moshier or；Copyright © 2017-2018 Arm Limited

~~~text
rust-lang/libm as a whole is available for use under the MIT license:

------------------------------------------------------------------------------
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
------------------------------------------------------------------------------

This Rust library contains the following copyrights:


Portions of this software are derived from third-party works licensed under
terms compatible with the above MIT license:

* musl libc https://www.musl-libc.org/. This library contains the following
  copyright:


* The CORE-MATH project https://core-math.gitlabpages.inria.fr/. CORE-MATH
  routines are available under the MIT license on a per-file basis.

The musl libc COPYRIGHT file also includes the following notice relevant to
math portions of the library:

------------------------------------------------------------------------------
Much of the math library code (src/math/* and src/complex/*) is
and labelled as such in comments in the individual source files. All
have been licensed under extremely permissive terms.
------------------------------------------------------------------------------
~~~

### 31. MIT（1 个包）

- dom_query 0.27.0：Copyright (c) 2023 Mykola Humanov

~~~text
MIT License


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

---

This project contains portions of code and architectural concepts originally 
derived from the "nipper" project (https://github.com/importcjj/nipper), 
developed by Chen Jiaju, licensed under the MIT License and the Apache License 2.0 (dual licensed).
~~~

### 32. MIT（1 个包）

- ring 0.17.14（src/polyfill/once_cell/LICENSE-MIT）

~~~text
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHOR OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
~~~

### 33. MIT（1 个包）

- zip 4.6.1：Copyright (c) 2014 Mathijs van de Nes

~~~text
The MIT License (MIT)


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

Some files in the "tests/data" subdirectory of this repository are under other
licences; see files named LICENSE.*.txt for details.
~~~

### 34. MPL-2.0（4 个包）

- cssparser 0.29.6
- cssparser 0.36.0
- cssparser-macros 0.6.1
- dtoa-short 0.3.5

~~~text
Mozilla Public License Version 2.0
==================================

1. Definitions
--------------

1.1. "Contributor"
    means each individual or legal entity that creates, contributes to
    the creation of, or owns Covered Software.

1.2. "Contributor Version"
    means the combination of the Contributions of others (if any) used
    by a Contributor and that particular Contributor's Contribution.

1.3. "Contribution"
    means Covered Software of a particular Contributor.

1.4. "Covered Software"
    means Source Code Form to which the initial Contributor has attached
    the notice in Exhibit A, the Executable Form of such Source Code
    Form, and Modifications of such Source Code Form, in each case
    including portions thereof.

1.5. "Incompatible With Secondary Licenses"
    means

    (a) that the initial Contributor has attached the notice described
        in Exhibit B to the Covered Software; or

    (b) that the Covered Software was made available under the terms of
        version 1.1 or earlier of the License, but not also under the
        terms of a Secondary License.

1.6. "Executable Form"
    means any form of the work other than Source Code Form.

1.7. "Larger Work"
    means a work that combines Covered Software with other material, in 
    a separate file or files, that is not Covered Software.

1.8. "License"
    means this document.

1.9. "Licensable"
    means having the right to grant, to the maximum extent possible,
    whether at the time of the initial grant or subsequently, any and
    all of the rights conveyed by this License.

1.10. "Modifications"
    means any of the following:

    (a) any file in Source Code Form that results from an addition to,
        deletion from, or modification of the contents of Covered
        Software; or

    (b) any new file in Source Code Form that contains any Covered
        Software.

1.11. "Patent Claims" of a Contributor
    means any patent claim(s), including without limitation, method,
    process, and apparatus claims, in any patent Licensable by such
    Contributor that would be infringed, but for the grant of the
    License, by the making, using, selling, offering for sale, having
    made, import, or transfer of either its Contributions or its
    Contributor Version.

1.12. "Secondary License"
    means either the GNU General Public License, Version 2.0, the GNU
    Lesser General Public License, Version 2.1, the GNU Affero General
    Public License, Version 3.0, or any later versions of those
    licenses.

1.13. "Source Code Form"
    means the form of the work preferred for making modifications.

1.14. "You" (or "Your")
    means an individual or a legal entity exercising rights under this
    License. For legal entities, "You" includes any entity that
    controls, is controlled by, or is under common control with You. For
    purposes of this definition, "control" means (a) the power, direct
    or indirect, to cause the direction or management of such entity,
    whether by contract or otherwise, or (b) ownership of more than
    fifty percent (50%) of the outstanding shares or beneficial
    ownership of such entity.

2. License Grants and Conditions
--------------------------------

2.1. Grants

Each Contributor hereby grants You a world-wide, royalty-free,
non-exclusive license:

(a) under intellectual property rights (other than patent or trademark)
    Licensable by such Contributor to use, reproduce, make available,
    modify, display, perform, distribute, and otherwise exploit its
    Contributions, either on an unmodified basis, with Modifications, or
    as part of a Larger Work; and

(b) under Patent Claims of such Contributor to make, use, sell, offer
    for sale, have made, import, and otherwise transfer either its
    Contributions or its Contributor Version.

2.2. Effective Date

The licenses granted in Section 2.1 with respect to any Contribution
become effective for each Contribution on the date the Contributor first
distributes such Contribution.

2.3. Limitations on Grant Scope

The licenses granted in this Section 2 are the only rights granted under
this License. No additional rights or licenses will be implied from the
distribution or licensing of Covered Software under this License.
Notwithstanding Section 2.1(b) above, no patent license is granted by a
Contributor:

(a) for any code that a Contributor has removed from Covered Software;
    or

(b) for infringements caused by: (i) Your and any other third party's
    modifications of Covered Software, or (ii) the combination of its
    Contributions with other software (except as part of its Contributor
    Version); or

(c) under Patent Claims infringed by Covered Software in the absence of
    its Contributions.

This License does not grant any rights in the trademarks, service marks,
or logos of any Contributor (except as may be necessary to comply with
the notice requirements in Section 3.4).

2.4. Subsequent Licenses

No Contributor makes additional grants as a result of Your choice to
distribute the Covered Software under a subsequent version of this
License (see Section 10.2) or under the terms of a Secondary License (if
permitted under the terms of Section 3.3).

2.5. Representation

Each Contributor represents that the Contributor believes its
Contributions are its original creation(s) or it has sufficient rights
to grant the rights to its Contributions conveyed by this License.

2.6. Fair Use

This License is not intended to limit any rights You have under
applicable copyright doctrines of fair use, fair dealing, or other
equivalents.

2.7. Conditions

Sections 3.1, 3.2, 3.3, and 3.4 are conditions of the licenses granted
in Section 2.1.

3. Responsibilities
-------------------

3.1. Distribution of Source Form

All distribution of Covered Software in Source Code Form, including any
Modifications that You create or to which You contribute, must be under
the terms of this License. You must inform recipients that the Source
Code Form of the Covered Software is governed by the terms of this
License, and how they can obtain a copy of this License. You may not
attempt to alter or restrict the recipients' rights in the Source Code
Form.

3.2. Distribution of Executable Form

If You distribute Covered Software in Executable Form then:

(a) such Covered Software must also be made available in Source Code
    Form, as described in Section 3.1, and You must inform recipients of
    the Executable Form how they can obtain a copy of such Source Code
    Form by reasonable means in a timely manner, at a charge no more
    than the cost of distribution to the recipient; and

(b) You may distribute such Executable Form under the terms of this
    License, or sublicense it under different terms, provided that the
    license for the Executable Form does not attempt to limit or alter
    the recipients' rights in the Source Code Form under this License.

3.3. Distribution of a Larger Work

You may create and distribute a Larger Work under terms of Your choice,
provided that You also comply with the requirements of this License for
the Covered Software. If the Larger Work is a combination of Covered
Software with a work governed by one or more Secondary Licenses, and the
Covered Software is not Incompatible With Secondary Licenses, this
License permits You to additionally distribute such Covered Software
under the terms of such Secondary License(s), so that the recipient of
the Larger Work may, at their option, further distribute the Covered
Software under the terms of either this License or such Secondary
License(s).

3.4. Notices

You may not remove or alter the substance of any license notices
(including copyright notices, patent notices, disclaimers of warranty,
or limitations of liability) contained within the Source Code Form of
the Covered Software, except that You may alter any license notices to
the extent required to remedy known factual inaccuracies.

3.5. Application of Additional Terms

You may choose to offer, and to charge a fee for, warranty, support,
indemnity or liability obligations to one or more recipients of Covered
Software. However, You may do so only on Your own behalf, and not on
behalf of any Contributor. You must make it absolutely clear that any
such warranty, support, indemnity, or liability obligation is offered by
You alone, and You hereby agree to indemnify every Contributor for any
liability incurred by such Contributor as a result of warranty, support,
indemnity or liability terms You offer. You may include additional
disclaimers of warranty and limitations of liability specific to any
jurisdiction.

4. Inability to Comply Due to Statute or Regulation
---------------------------------------------------

If it is impossible for You to comply with any of the terms of this
License with respect to some or all of the Covered Software due to
statute, judicial order, or regulation then You must: (a) comply with
the terms of this License to the maximum extent possible; and (b)
describe the limitations and the code they affect. Such description must
be placed in a text file included with all distributions of the Covered
Software under this License. Except to the extent prohibited by statute
or regulation, such description must be sufficiently detailed for a
recipient of ordinary skill to be able to understand it.

5. Termination
--------------

5.1. The rights granted under this License will terminate automatically
if You fail to comply with any of its terms. However, if You become
compliant, then the rights granted under this License from a particular
Contributor are reinstated (a) provisionally, unless and until such
Contributor explicitly and finally terminates Your grants, and (b) on an
ongoing basis, if such Contributor fails to notify You of the
non-compliance by some reasonable means prior to 60 days after You have
come back into compliance. Moreover, Your grants from a particular
Contributor are reinstated on an ongoing basis if such Contributor
notifies You of the non-compliance by some reasonable means, this is the
first time You have received notice of non-compliance with this License
from such Contributor, and You become compliant prior to 30 days after
Your receipt of the notice.

5.2. If You initiate litigation against any entity by asserting a patent
infringement claim (excluding declaratory judgment actions,
counter-claims, and cross-claims) alleging that a Contributor Version
directly or indirectly infringes any patent, then the rights granted to
You by any and all Contributors for the Covered Software under Section
2.1 of this License shall terminate.

5.3. In the event of termination under Sections 5.1 or 5.2 above, all
end user license agreements (excluding distributors and resellers) which
have been validly granted by You or Your distributors under this License
prior to termination shall survive termination.

************************************************************************
*                                                                      *
*  6. Disclaimer of Warranty                                           *
*  -------------------------                                           *
*                                                                      *
*  Covered Software is provided under this License on an "as is"       *
*  basis, without warranty of any kind, either expressed, implied, or  *
*  statutory, including, without limitation, warranties that the       *
*  Covered Software is free of defects, merchantable, fit for a        *
*  particular purpose or non-infringing. The entire risk as to the     *
*  quality and performance of the Covered Software is with You.        *
*  Should any Covered Software prove defective in any respect, You     *
*  (not any Contributor) assume the cost of any necessary servicing,   *
*  repair, or correction. This disclaimer of warranty constitutes an   *
*  essential part of this License. No use of any Covered Software is   *
*  authorized under this License except under this disclaimer.         *
*                                                                      *
************************************************************************

************************************************************************
*                                                                      *
*  7. Limitation of Liability                                          *
*  --------------------------                                          *
*                                                                      *
*  Under no circumstances and under no legal theory, whether tort      *
*  (including negligence), contract, or otherwise, shall any           *
*  Contributor, or anyone who distributes Covered Software as          *
*  permitted above, be liable to You for any direct, indirect,         *
*  special, incidental, or consequential damages of any character      *
*  including, without limitation, damages for lost profits, loss of    *
*  goodwill, work stoppage, computer failure or malfunction, or any    *
*  and all other commercial damages or losses, even if such party      *
*  shall have been informed of the possibility of such damages. This   *
*  limitation of liability shall not apply to liability for death or   *
*  personal injury resulting from such party's negligence to the       *
*  extent applicable law prohibits such limitation. Some               *
*  jurisdictions do not allow the exclusion or limitation of           *
*  incidental or consequential damages, so this exclusion and          *
*  limitation may not apply to You.                                    *
*                                                                      *
************************************************************************

8. Litigation
-------------

Any litigation relating to this License may be brought only in the
courts of a jurisdiction where the defendant maintains its principal
place of business and such litigation shall be governed by laws of that
jurisdiction, without reference to its conflict-of-law provisions.
Nothing in this Section shall prevent a party's ability to bring
cross-claims or counter-claims.

9. Miscellaneous
----------------

This License represents the complete agreement concerning the subject
matter hereof. If any provision of this License is held to be
unenforceable, such provision shall be reformed only to the extent
necessary to make it enforceable. Any law or regulation which provides
that the language of a contract shall be construed against the drafter
shall not be used to construe this License against a Contributor.

10. Versions of the License
---------------------------

10.1. New Versions

Mozilla Foundation is the license steward. Except as provided in Section
10.3, no one other than the license steward has the right to modify or
publish new versions of this License. Each version will be given a
distinguishing version number.

10.2. Effect of New Versions

You may distribute the Covered Software under the terms of the version
of the License under which You originally received the Covered Software,
or under the terms of any subsequent version published by the license
steward.

10.3. Modified Versions

If you create software not governed by this License, and you want to
create a new license for such software, you may create and use a
modified version of this License if you rename the license and remove
any references to the name of the license steward (except to note that
such modified license differs from this License).

10.4. Distributing Source Code Form that is Incompatible With Secondary
Licenses

If You choose to distribute Source Code Form that is Incompatible With
Secondary Licenses under the terms of this version of the License, the
notice described in Exhibit B of this License must be attached.

Exhibit A - Source Code Form License Notice
-------------------------------------------

  This Source Code Form is subject to the terms of the Mozilla Public
  License, v. 2.0. If a copy of the MPL was not distributed with this
  file, You can obtain one at http://mozilla.org/MPL/2.0/.

If it is not possible or desirable to put the notice in a particular
file, then You may include the notice in a location (such as a LICENSE
file in a relevant directory) where a recipient would be likely to look
for such a notice.

You may add additional accurate notices of copyright ownership.

Exhibit B - "Incompatible With Secondary Licenses" Notice
---------------------------------------------------------

  This Source Code Form is "Incompatible With Secondary Licenses", as
  defined by the Mozilla Public License, v. 2.0.
~~~

### 35. MPL-2.0（1 个包）

- option-ext 0.2.0

~~~text
Mozilla Public License Version 2.0
==================================

1. Definitions
--------------

1.1. "Contributor"
    means each individual or legal entity that creates, contributes to
    the creation of, or owns Covered Software.

1.2. "Contributor Version"
    means the combination of the Contributions of others (if any) used
    by a Contributor and that particular Contributor's Contribution.

1.3. "Contribution"
    means Covered Software of a particular Contributor.

1.4. "Covered Software"
    means Source Code Form to which the initial Contributor has attached
    the notice in Exhibit A, the Executable Form of such Source Code
    Form, and Modifications of such Source Code Form, in each case
    including portions thereof.

1.5. "Incompatible With Secondary Licenses"
    means

    (a) that the initial Contributor has attached the notice described
        in Exhibit B to the Covered Software; or

    (b) that the Covered Software was made available under the terms of
        version 1.1 or earlier of the License, but not also under the
        terms of a Secondary License.

1.6. "Executable Form"
    means any form of the work other than Source Code Form.

1.7. "Larger Work"
    means a work that combines Covered Software with other material, in 
    a separate file or files, that is not Covered Software.

1.8. "License"
    means this document.

1.9. "Licensable"
    means having the right to grant, to the maximum extent possible,
    whether at the time of the initial grant or subsequently, any and
    all of the rights conveyed by this License.

1.10. "Modifications"
    means any of the following:

    (a) any file in Source Code Form that results from an addition to,
        deletion from, or modification of the contents of Covered
        Software; or

    (b) any new file in Source Code Form that contains any Covered
        Software.

1.11. "Patent Claims" of a Contributor
    means any patent claim(s), including without limitation, method,
    process, and apparatus claims, in any patent Licensable by such
    Contributor that would be infringed, but for the grant of the
    License, by the making, using, selling, offering for sale, having
    made, import, or transfer of either its Contributions or its
    Contributor Version.

1.12. "Secondary License"
    means either the GNU General Public License, Version 2.0, the GNU
    Lesser General Public License, Version 2.1, the GNU Affero General
    Public License, Version 3.0, or any later versions of those
    licenses.

1.13. "Source Code Form"
    means the form of the work preferred for making modifications.

1.14. "You" (or "Your")
    means an individual or a legal entity exercising rights under this
    License. For legal entities, "You" includes any entity that
    controls, is controlled by, or is under common control with You. For
    purposes of this definition, "control" means (a) the power, direct
    or indirect, to cause the direction or management of such entity,
    whether by contract or otherwise, or (b) ownership of more than
    fifty percent (50%) of the outstanding shares or beneficial
    ownership of such entity.

2. License Grants and Conditions
--------------------------------

2.1. Grants

Each Contributor hereby grants You a world-wide, royalty-free,
non-exclusive license:

(a) under intellectual property rights (other than patent or trademark)
    Licensable by such Contributor to use, reproduce, make available,
    modify, display, perform, distribute, and otherwise exploit its
    Contributions, either on an unmodified basis, with Modifications, or
    as part of a Larger Work; and

(b) under Patent Claims of such Contributor to make, use, sell, offer
    for sale, have made, import, and otherwise transfer either its
    Contributions or its Contributor Version.

2.2. Effective Date

The licenses granted in Section 2.1 with respect to any Contribution
become effective for each Contribution on the date the Contributor first
distributes such Contribution.

2.3. Limitations on Grant Scope

The licenses granted in this Section 2 are the only rights granted under
this License. No additional rights or licenses will be implied from the
distribution or licensing of Covered Software under this License.
Notwithstanding Section 2.1(b) above, no patent license is granted by a
Contributor:

(a) for any code that a Contributor has removed from Covered Software;
    or

(b) for infringements caused by: (i) Your and any other third party's
    modifications of Covered Software, or (ii) the combination of its
    Contributions with other software (except as part of its Contributor
    Version); or

(c) under Patent Claims infringed by Covered Software in the absence of
    its Contributions.

This License does not grant any rights in the trademarks, service marks,
or logos of any Contributor (except as may be necessary to comply with
the notice requirements in Section 3.4).

2.4. Subsequent Licenses

No Contributor makes additional grants as a result of Your choice to
distribute the Covered Software under a subsequent version of this
License (see Section 10.2) or under the terms of a Secondary License (if
permitted under the terms of Section 3.3).

2.5. Representation

Each Contributor represents that the Contributor believes its
Contributions are its original creation(s) or it has sufficient rights
to grant the rights to its Contributions conveyed by this License.

2.6. Fair Use

This License is not intended to limit any rights You have under
applicable copyright doctrines of fair use, fair dealing, or other
equivalents.

2.7. Conditions

Sections 3.1, 3.2, 3.3, and 3.4 are conditions of the licenses granted
in Section 2.1.

3. Responsibilities
-------------------

3.1. Distribution of Source Form

All distribution of Covered Software in Source Code Form, including any
Modifications that You create or to which You contribute, must be under
the terms of this License. You must inform recipients that the Source
Code Form of the Covered Software is governed by the terms of this
License, and how they can obtain a copy of this License. You may not
attempt to alter or restrict the recipients' rights in the Source Code
Form.

3.2. Distribution of Executable Form

If You distribute Covered Software in Executable Form then:

(a) such Covered Software must also be made available in Source Code
    Form, as described in Section 3.1, and You must inform recipients of
    the Executable Form how they can obtain a copy of such Source Code
    Form by reasonable means in a timely manner, at a charge no more
    than the cost of distribution to the recipient; and

(b) You may distribute such Executable Form under the terms of this
    License, or sublicense it under different terms, provided that the
    license for the Executable Form does not attempt to limit or alter
    the recipients' rights in the Source Code Form under this License.

3.3. Distribution of a Larger Work

You may create and distribute a Larger Work under terms of Your choice,
provided that You also comply with the requirements of this License for
the Covered Software. If the Larger Work is a combination of Covered
Software with a work governed by one or more Secondary Licenses, and the
Covered Software is not Incompatible With Secondary Licenses, this
License permits You to additionally distribute such Covered Software
under the terms of such Secondary License(s), so that the recipient of
the Larger Work may, at their option, further distribute the Covered
Software under the terms of either this License or such Secondary
License(s).

3.4. Notices

You may not remove or alter the substance of any license notices
(including copyright notices, patent notices, disclaimers of warranty,
or limitations of liability) contained within the Source Code Form of
the Covered Software, except that You may alter any license notices to
the extent required to remedy known factual inaccuracies.

3.5. Application of Additional Terms

You may choose to offer, and to charge a fee for, warranty, support,
indemnity or liability obligations to one or more recipients of Covered
Software. However, You may do so only on Your own behalf, and not on
behalf of any Contributor. You must make it absolutely clear that any
such warranty, support, indemnity, or liability obligation is offered by
You alone, and You hereby agree to indemnify every Contributor for any
liability incurred by such Contributor as a result of warranty, support,
indemnity or liability terms You offer. You may include additional
disclaimers of warranty and limitations of liability specific to any
jurisdiction.

4. Inability to Comply Due to Statute or Regulation
---------------------------------------------------

If it is impossible for You to comply with any of the terms of this
License with respect to some or all of the Covered Software due to
statute, judicial order, or regulation then You must: (a) comply with
the terms of this License to the maximum extent possible; and (b)
describe the limitations and the code they affect. Such description must
be placed in a text file included with all distributions of the Covered
Software under this License. Except to the extent prohibited by statute
or regulation, such description must be sufficiently detailed for a
recipient of ordinary skill to be able to understand it.

5. Termination
--------------

5.1. The rights granted under this License will terminate automatically
if You fail to comply with any of its terms. However, if You become
compliant, then the rights granted under this License from a particular
Contributor are reinstated (a) provisionally, unless and until such
Contributor explicitly and finally terminates Your grants, and (b) on an
ongoing basis, if such Contributor fails to notify You of the
non-compliance by some reasonable means prior to 60 days after You have
come back into compliance. Moreover, Your grants from a particular
Contributor are reinstated on an ongoing basis if such Contributor
notifies You of the non-compliance by some reasonable means, this is the
first time You have received notice of non-compliance with this License
from such Contributor, and You become compliant prior to 30 days after
Your receipt of the notice.

5.2. If You initiate litigation against any entity by asserting a patent
infringement claim (excluding declaratory judgment actions,
counter-claims, and cross-claims) alleging that a Contributor Version
directly or indirectly infringes any patent, then the rights granted to
You by any and all Contributors for the Covered Software under Section
2.1 of this License shall terminate.

5.3. In the event of termination under Sections 5.1 or 5.2 above, all
end user license agreements (excluding distributors and resellers) which
have been validly granted by You or Your distributors under this License
prior to termination shall survive termination.

************************************************************************
*                                                                      *
*  6. Disclaimer of Warranty                                           *
*  -------------------------                                           *
*                                                                      *
*  Covered Software is provided under this License on an "as is"       *
*  basis, without warranty of any kind, either expressed, implied, or  *
*  statutory, including, without limitation, warranties that the       *
*  Covered Software is free of defects, merchantable, fit for a        *
*  particular purpose or non-infringing. The entire risk as to the     *
*  quality and performance of the Covered Software is with You.        *
*  Should any Covered Software prove defective in any respect, You     *
*  (not any Contributor) assume the cost of any necessary servicing,   *
*  repair, or correction. This disclaimer of warranty constitutes an   *
*  essential part of this License. No use of any Covered Software is   *
*  authorized under this License except under this disclaimer.         *
*                                                                      *
************************************************************************

************************************************************************
*                                                                      *
*  7. Limitation of Liability                                          *
*  --------------------------                                          *
*                                                                      *
*  Under no circumstances and under no legal theory, whether tort      *
*  (including negligence), contract, or otherwise, shall any           *
*  Contributor, or anyone who distributes Covered Software as          *
*  permitted above, be liable to You for any direct, indirect,         *
*  special, incidental, or consequential damages of any character      *
*  including, without limitation, damages for lost profits, loss of    *
*  goodwill, work stoppage, computer failure or malfunction, or any    *
*  and all other commercial damages or losses, even if such party      *
*  shall have been informed of the possibility of such damages. This   *
*  limitation of liability shall not apply to liability for death or   *
*  personal injury resulting from such party's negligence to the       *
*  extent applicable law prohibits such limitation. Some               *
*  jurisdictions do not allow the exclusion or limitation of           *
*  incidental or consequential damages, so this exclusion and          *
*  limitation may not apply to You.                                    *
*                                                                      *
************************************************************************

8. Litigation
-------------

Any litigation relating to this License may be brought only in the
courts of a jurisdiction where the defendant maintains its principal
place of business and such litigation shall be governed by laws of that
jurisdiction, without reference to its conflict-of-law provisions.
Nothing in this Section shall prevent a party's ability to bring
cross-claims or counter-claims.

9. Miscellaneous
----------------

This License represents the complete agreement concerning the subject
matter hereof. If any provision of this License is held to be
unenforceable, such provision shall be reformed only to the extent
necessary to make it enforceable. Any law or regulation which provides
that the language of a contract shall be construed against the drafter
shall not be used to construe this License against a Contributor.

10. Versions of the License
---------------------------

10.1. New Versions

Mozilla Foundation is the license steward. Except as provided in Section
10.3, no one other than the license steward has the right to modify or
publish new versions of this License. Each version will be given a
distinguishing version number.

10.2. Effect of New Versions

You may distribute the Covered Software under the terms of the version
of the License under which You originally received the Covered Software,
or under the terms of any subsequent version published by the license
steward.

10.3. Modified Versions

If you create software not governed by this License, and you want to
create a new license for such software, you may create and use a
modified version of this License if you rename the license and remove
any references to the name of the license steward (except to note that
such modified license differs from this License).

10.4. Distributing Source Code Form that is Incompatible With Secondary
Licenses

If You choose to distribute Source Code Form that is Incompatible With
Secondary Licenses under the terms of this version of the License, the
notice described in Exhibit B of this License must be attached.

Exhibit A - Source Code Form License Notice
-------------------------------------------

  This Source Code Form is subject to the terms of the Mozilla Public
  License, v. 2.0. If a copy of the MPL was not distributed with this
  file, You can obtain one at https://mozilla.org/MPL/2.0/.

If it is not possible or desirable to put the notice in a particular
file, then You may include the notice in a location (such as a LICENSE
file in a relevant directory) where a recipient would be likely to look
for such a notice.

You may add additional accurate notices of copyright ownership.

Exhibit B - "Incompatible With Secondary Licenses" Notice
---------------------------------------------------------

  This Source Code Form is "Incompatible With Secondary Licenses", as
  defined by the Mozilla Public License, v. 2.0.
~~~

### 36. Unicode（18 个包）

- icu_collections 2.1.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- icu_locale_core 2.1.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- icu_normalizer 2.1.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- icu_normalizer_data 2.1.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- icu_properties 2.1.2：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- icu_properties_data 2.1.2：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- icu_provider 2.1.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- litemap 0.8.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- potential_utf 0.1.4：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- tinystr 0.8.2：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- writeable 0.6.2：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- yoke 0.8.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- yoke-derive 0.8.1：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- zerofrom 0.1.6：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- zerofrom-derive 0.1.6：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- zerotrie 0.2.3：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- zerovec 0.11.5：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.
- zerovec-derive 0.11.2：COPYRIGHT AND PERMISSION NOTICE；Copyright © 2020-2024 Unicode, Inc.

~~~text
UNICODE LICENSE V3



NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.

SPDX-License-Identifier: Unicode-3.0

—

Portions of ICU4X may have been adapted from ICU4C and/or ICU4J.
ICU 1.8.1 to ICU 57.1 © 1995-2016 International Business Machines Corporation and others.
~~~

### 37. Unicode（2 个包）

- unicode-ident 1.0.24：COPYRIGHT AND PERMISSION NOTICE；Copyright © 1991-2023 Unicode, Inc.
- unicode-ident 1.0.27：COPYRIGHT AND PERMISSION NOTICE；Copyright © 1991-2023 Unicode, Inc.

~~~text
UNICODE LICENSE V3



NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
~~~

### 38. Zlib（2 个包）

- foldhash 0.1.5：Copyright (c) 2024 Orson Peters
- foldhash 0.2.0：Copyright (c) 2024 Orson Peters

~~~text
This software is provided 'as-is', without any express or implied warranty. In
no event will the authors be held liable for any damages arising from the use of
this software.

Permission is granted to anyone to use this software for any purpose, including
commercial applications, and to alter it and redistribute it freely, subject to
the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim
    that you wrote the original software. If you use this software in a product,
    an acknowledgment in the product documentation would be appreciated but is
    not required.

2. Altered source versions must be plainly marked as such, and must not be
    misrepresented as being the original software.

3. This notice may not be removed or altered from any source distribution.
~~~

## NOTICE 和第三方声明文件

下面这些文件按原样附上（Apache-2.0 要求随附 NOTICE）。

### tauri-plugin-autostart 2.5.1：LICENSE.spdx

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

### fst 0.4.7：COPYING

~~~text
This project is dual-licensed under the Unlicense and MIT licenses.

You may use this code under the terms of either license.
~~~

### security-framework 3.7.0：THIRD_PARTY

~~~text
This project contains documentation adapted from Apple Inc.'s Security Framework
under the following license:

APPLE PUBLIC SOURCE LICENSE
Version 2.0 -  August 6, 2003

Please read this License carefully before downloading this software.  By downloading or using this software, you are agreeing to be bound by the terms of this License.  If you do not or cannot agree to the terms of this License, please do not download or use the software.

Apple Note:  In January 2007, Apple changed its corporate name from "Apple Computer, Inc." to "Apple Inc."  This change has been reflected below and copyright years updated, but no other changes have been made to the APSL 2.0.

1.  General; Definitions.  This License applies to any program or other work which Apple Inc. ("Apple") makes publicly available and which contains a notice placed by Apple identifying such program or work as "Original Code" and stating that it is subject to the terms of this Apple Public Source License version 2.0 ("License").  As used in this License:

1.1  "Applicable Patent Rights" mean:  (a) in the case where Apple is the grantor of rights, (i) claims of patents that are now or hereafter acquired, owned by or assigned to Apple and (ii) that cover subject matter contained in the Original Code, but only to the extent necessary to use, reproduce and/or distribute the Original Code without infringement; and (b) in the case where You are the grantor of rights, (i) claims of patents that are now or hereafter acquired, owned by or assigned to You and (ii) that cover subject matter in Your Modifications, taken alone or in combination with Original Code.

1.2 "Contributor" means any person or entity that creates or contributes to the creation of Modifications.

1.3  "Covered Code" means the Original Code, Modifications, the combination of Original Code and any Modifications, and/or any respective portions thereof.

1.4 "Externally Deploy" means: (a) to sublicense, distribute or otherwise make Covered Code available, directly or indirectly, to anyone other than You; and/or (b) to use Covered Code, alone or as part of a Larger Work, in any way to provide a service, including but not limited to delivery of content, through electronic communication with a client other than You.

1.5 "Larger Work" means a work which combines Covered Code or portions thereof with code not governed by the terms of this License.

1.6 "Modifications" mean any addition to, deletion from, and/or change to, the substance and/or structure of the Original Code, any previous Modifications, the combination of Original Code and any previous Modifications, and/or any respective portions thereof.  When code is released as a series of files, a Modification is:  (a) any addition to or deletion from the contents of a file containing Covered Code; and/or (b) any new file or other representation of computer program statements that contains any part of Covered Code. 

1.7 "Original Code" means (a) the Source Code of a program or other work as originally made available by Apple under this License, including the Source Code of any updates or upgrades to such programs or works made available by Apple under this License, and that has been expressly identified by Apple as such in the header file(s) of such work; and (b) the object code compiled from such Source Code and originally made available by Apple under this License

1.8 "Source Code" means the human readable form of a program or other work that is suitable for making modifications to it, including all modules it contains, plus any associated interface definition files, scripts used to control compilation and installation of an executable (object code).

1.9 "You" or "Your" means an individual or a legal entity exercising rights under this License.  For legal entities, "You" or "Your" includes any entity which controls, is controlled by, or is under common control with, You, where "control" means (a) the power, direct or indirect, to cause the direction or management of such entity, whether by contract or otherwise, or (b) ownership of fifty percent (50%) or more of the outstanding shares or beneficial ownership of such entity.

2.  Permitted Uses; Conditions & Restrictions.   Subject to the terms and conditions of this License, Apple hereby grants You, effective on the date You accept this License and download the Original Code, a world-wide, royalty-free, non-exclusive license, to the extent of Apple's Applicable Patent Rights and copyrights covering the Original Code, to do the following:

2.1 Unmodified Code.  You may use, reproduce, display, perform, internally distribute within Your organization, and Externally Deploy verbatim, unmodified copies of the Original Code, for commercial or non-commercial purposes, provided that in each instance:

(a) You must retain and reproduce in all copies of Original Code the copyright and other proprietary notices and disclaimers of Apple as they appear in the Original Code, and keep intact all notices in the Original Code that refer to this License; and

(b)     You must include a copy of this License with every copy of Source Code of Covered Code and documentation You distribute or Externally Deploy, and You may not offer or impose any terms on such Source Code that alter or restrict this License or the recipients' rights hereunder, except as permitted under Section 6.

2.2 Modified Code.  You may modify Covered Code and use, reproduce, display, perform, internally distribute within Your organization, and Externally Deploy Your Modifications and Covered Code, for commercial or non-commercial purposes, provided that in each instance You also meet all of these conditions:

(a) You must satisfy all the conditions of Section 2.1 with respect to the Source Code of the Covered Code; 

(b) You must duplicate, to the extent it does not already exist, the notice in Exhibit A in each file of the Source Code of all Your Modifications, and cause the modified files to carry prominent notices stating that You changed the files and the date of any change; and

(c) If You Externally Deploy Your Modifications, You must make Source Code of all Your Externally Deployed Modifications either available to those to whom You have Externally Deployed Your Modifications, or publicly available.  Source Code of Your Externally Deployed Modifications must be released under the terms set forth in this License, including the license grants set forth in Section 3 below, for as long as you Externally Deploy the Covered Code or twelve (12) months from the date of initial External Deployment, whichever is longer. You should preferably distribute the Source Code of Your Externally Deployed Modifications electronically (e.g. download from a web site).

2.3 Distribution of Executable Versions.  In addition, if You Externally Deploy Covered Code (Original Code and/or Modifications) in object code, executable form only, You must include a prominent notice, in the code itself as well as in related documentation, stating that Source Code of the Covered Code is available under the terms of this License with information on how and where to obtain such Source Code.  

2.4 Third Party Rights.  You expressly acknowledge and agree that although Apple and each Contributor grants the licenses to their respective portions of the Covered Code set forth herein, no assurances are provided by Apple or any Contributor that the Covered Code does not infringe the patent or other intellectual property rights of any other entity. Apple and each Contributor disclaim any liability to You for claims brought by any other entity based on infringement of intellectual property rights or otherwise. As a condition to exercising the rights and licenses granted hereunder, You hereby assume sole responsibility to secure any other intellectual property rights needed, if any. For example, if a third party patent license is required to allow You to distribute the Covered Code, it is Your responsibility to acquire that license before distributing the Covered Code.

3.  Your Grants.  In consideration of, and as a condition to, the licenses granted to You under this License, You hereby grant to any person or entity receiving or distributing Covered Code under this License a non-exclusive, royalty-free, perpetual, irrevocable license, under Your Applicable Patent Rights and other intellectual property rights (other than patent) owned or controlled by You, to use, reproduce, display, perform, modify, sublicense, distribute and Externally Deploy Your Modifications of the same scope and extent as Apple's licenses under Sections 2.1 and 2.2 above.  

4.  Larger Works.  You may create a Larger Work by combining Covered Code with other code not governed by the terms of this License and distribute the Larger Work as a single product.  In each such instance, You must make sure the requirements of this License are fulfilled for the Covered Code or any portion thereof. 

5.  Limitations on Patent License.   Except as expressly stated in Section 2, no other patent rights, express or implied, are granted by Apple herein.  Modifications and/or Larger Works may require additional patent licenses from Apple which Apple may grant in its sole discretion.  

6.  Additional Terms.  You may choose to offer, and to charge a fee for, warranty, support, indemnity or liability obligations and/or other rights consistent with the scope of the license granted herein ("Additional Terms") to one or more recipients of Covered Code. However, You may do so only on Your own behalf and as Your sole responsibility, and not on behalf of Apple or any Contributor. You must obtain the recipient's agreement that any such Additional Terms are offered by You alone, and You hereby agree to indemnify, defend and hold Apple and every Contributor harmless for any liability incurred by or claims asserted against Apple or such Contributor by reason of any such Additional Terms. 

7.  Versions of the License.  Apple may publish revised and/or new versions of this License from time to time.  Each version will be given a distinguishing version number.  Once Original Code has been published under a particular version of this License, You may continue to use it under the terms of that version. You may also choose to use such Original Code under the terms of any subsequent version of this License published by Apple.  No one other than Apple has the right to modify the terms applicable to Covered Code created under this License.  

8.  NO WARRANTY OR SUPPORT.  The Covered Code may contain in whole or in part pre-release, untested, or not fully tested works.  The Covered Code may contain errors that could cause failures or loss of data, and may be incomplete or contain inaccuracies.  You expressly acknowledge and agree that use of the Covered Code, or any portion thereof, is at Your sole and entire risk.  THE COVERED CODE IS PROVIDED "AS IS" AND WITHOUT WARRANTY, UPGRADES OR SUPPORT OF ANY KIND AND APPLE AND APPLE'S LICENSOR(S) (COLLECTIVELY REFERRED TO AS "APPLE" FOR THE PURPOSES OF SECTIONS 8 AND 9) AND ALL CONTRIBUTORS EXPRESSLY DISCLAIM ALL WARRANTIES AND/OR CONDITIONS, EXPRESS OR IMPLIED, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES AND/OR CONDITIONS OF MERCHANTABILITY, OF SATISFACTORY QUALITY, OF FITNESS FOR A PARTICULAR PURPOSE, OF ACCURACY, OF QUIET ENJOYMENT, AND NONINFRINGEMENT OF THIRD PARTY RIGHTS.  APPLE AND EACH CONTRIBUTOR DOES NOT WARRANT AGAINST INTERFERENCE WITH YOUR ENJOYMENT OF THE COVERED CODE, THAT THE FUNCTIONS CONTAINED IN THE COVERED CODE WILL MEET YOUR REQUIREMENTS, THAT THE OPERATION OF THE COVERED CODE WILL BE UNINTERRUPTED OR ERROR-FREE, OR THAT DEFECTS IN THE COVERED CODE WILL BE CORRECTED.  NO ORAL OR WRITTEN INFORMATION OR ADVICE GIVEN BY APPLE, AN APPLE AUTHORIZED REPRESENTATIVE OR ANY CONTRIBUTOR SHALL CREATE A WARRANTY.  You acknowledge that the Covered Code is not intended for use in the operation of nuclear facilities, aircraft navigation, communication systems, or air traffic control machines in which case the failure of the Covered Code could lead to death, personal injury, or severe physical or environmental damage.

9.  LIMITATION OF LIABILITY. TO THE EXTENT NOT PROHIBITED BY LAW, IN NO EVENT SHALL APPLE OR ANY CONTRIBUTOR BE LIABLE FOR ANY INCIDENTAL, SPECIAL, INDIRECT OR CONSEQUENTIAL DAMAGES ARISING OUT OF OR RELATING TO THIS LICENSE OR YOUR USE OR INABILITY TO USE THE COVERED CODE, OR ANY PORTION THEREOF, WHETHER UNDER A THEORY OF CONTRACT, WARRANTY, TORT (INCLUDING NEGLIGENCE), PRODUCTS LIABILITY OR OTHERWISE, EVEN IF APPLE OR SUCH CONTRIBUTOR HAS BEEN ADVISED OF THE POSSIBILITY OF SUCH DAMAGES AND NOTWITHSTANDING THE FAILURE OF ESSENTIAL PURPOSE OF ANY REMEDY. SOME JURISDICTIONS DO NOT ALLOW THE LIMITATION OF LIABILITY OF INCIDENTAL OR CONSEQUENTIAL DAMAGES, SO THIS LIMITATION MAY NOT APPLY TO YOU. In no event shall Apple's total liability to You for all damages (other than as may be required by applicable law) under this License exceed the amount of fifty dollars ($50.00).

10. Trademarks.  This License does not grant any rights to use the trademarks or trade names  "Apple", "Mac", "Mac OS", "QuickTime", "QuickTime Streaming Server" or any other trademarks, service marks, logos or trade names belonging to Apple (collectively "Apple Marks") or to any trademark, service mark, logo or trade name belonging to any Contributor.  You agree not to use any Apple Marks in or as part of the name of products derived from the Original Code or to endorse or promote products derived from the Original Code other than as expressly permitted by and in strict compliance at all times with Apple's third party trademark usage guidelines which are posted at http://www.apple.com/legal/guidelinesfor3rdparties.html.  

11. Ownership. Subject to the licenses granted under this License, each Contributor retains all rights, title and interest in and to any Modifications made by such Contributor.  Apple retains all rights, title and interest in and to the Original Code and any Modifications made by or on behalf of Apple ("Apple Modifications"), and such Apple Modifications will not be automatically subject to this License.  Apple may, at its sole discretion, choose to license such Apple Modifications under this License, or on different terms from those contained in this License or may choose not to license them at all.  

12. Termination.  

12.1    Termination.  This License and the rights granted hereunder will terminate:

(a) automatically without notice from Apple if You fail to comply with any term(s) of this License and fail to cure such breach within 30 days of becoming aware of such breach;
(b) immediately in the event of the circumstances described in Section 13.5(b); or
(c) automatically without notice from Apple if You, at any time during the term of this License, commence an action for patent infringement against Apple; provided that Apple did not first commence an action for patent infringement against You in that instance.

12.2    Effect of Termination.  Upon termination, You agree to immediately stop any further use, reproduction, modification, sublicensing and distribution of the Covered Code.  All sublicenses to the Covered Code which have been properly granted prior to termination shall survive any termination of this License.  Provisions which, by their nature, should remain in effect beyond the termination of this License shall survive, including but not limited to Sections 3, 5, 8, 9, 10, 11, 12.2 and 13.  No party will be liable to any other for compensation, indemnity or damages of any sort solely as a result of terminating this License in accordance with its terms, and termination of this License will be without prejudice to any other right or remedy of any party.

13.     Miscellaneous.

13.1    Government End Users.   The Covered Code is a "commercial item" as defined in FAR 2.101.  Government software and technical data rights in the Covered Code include only those rights customarily provided to the public as defined in this License. This customary commercial license in technical data and software is provided in accordance with FAR 12.211 (Technical Data) and 12.212 (Computer Software) and, for Department of Defense purchases, DFAR 252.227-7015 (Technical Data -- Commercial Items) and 227.7202-3 (Rights in Commercial Computer Software or Computer Software Documentation).  Accordingly, all U.S. Government End Users acquire Covered Code with only those rights set forth herein.

13.2    Relationship of Parties.  This License will not be construed as creating an agency, partnership, joint venture or any other form of legal association between or among You, Apple or any Contributor, and You will not represent to the contrary, whether expressly, by implication, appearance or otherwise.

13.3    Independent Development.   Nothing in this License will impair Apple's right to acquire, license, develop, have others develop for it, market and/or distribute technology or products that perform the same or similar functions as, or otherwise compete with, Modifications, Larger Works, technology or products that You may develop, produce, market or distribute.

13.4    Waiver; Construction.  Failure by Apple or any Contributor to enforce any provision of this License will not be deemed a waiver of future enforcement of that or any other provision.  Any law or regulation which provides that the language of a contract shall be construed against the drafter will not apply to this License.

13.5    Severability.  (a) If for any reason a court of competent jurisdiction finds any provision of this License, or portion thereof, to be unenforceable, that provision of the License will be enforced to the maximum extent permissible so as to effect the economic benefits and intent of the parties, and the remainder of this License will continue in full force and effect.  (b) Notwithstanding the foregoing, if applicable law prohibits or restricts You from fully and/or specifically complying with Sections 2 and/or 3 or prevents the enforceability of either of those Sections, this License will immediately terminate and You must immediately discontinue any use of the Covered Code and destroy all copies of it that are in your possession or control.

13.6    Dispute Resolution.  Any litigation or other dispute resolution between You and Apple relating to this License shall take place in the Northern District of California, and You and Apple hereby consent to the personal jurisdiction of, and venue in, the state and federal courts within that District with respect to this License. The application of the United Nations Convention on Contracts for the International Sale of Goods is expressly excluded.

13.7    Entire Agreement; Governing Law.  This License constitutes the entire agreement between the parties with respect to the subject matter hereof.  This License shall be governed by the laws of the United States and the State of California, except that body of California law concerning conflicts of law. 

Where You are located in the province of Quebec, Canada, the following clause applies:  The parties hereby confirm that they have requested that this License and all related documents be drafted in English.  Les parties ont exigé que le présent contrat et tous les documents connexes soient rédigés en anglais.

EXHIBIT A. 

"Portions Copyright (c) 1999-2007 Apple Inc.  All Rights Reserved.

This file contains Original Code and/or Modifications of Original Code as defined in and that are subject to the Apple Public Source License Version 2.0 (the 'License').  You may not use this file except in compliance with the License.  Please obtain a copy of the License at http://www.opensource.apple.com/apsl/ and read it before using this file.

The Original Code and all software distributed under the License are distributed on an 'AS IS' basis, WITHOUT WARRANTY OF ANY KIND, EITHER EXPRESS OR IMPLIED, AND APPLE HEREBY DISCLAIMS ALL SUCH WARRANTIES, INCLUDING WITHOUT LIMITATION, ANY WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE, QUIET ENJOYMENT OR NON-INFRINGEMENT.  Please see the License for the specific language governing rights and limitations under the License."
~~~

### visibility 0.1.1：LICENSE

~~~text
No license.
~~~

### muda 0.19.3：LICENSE.spdx

~~~text
SPDXVersion: SPDX-2.1
DataLicense: CC0-1.0
PackageName: muda
DataFormat: SPDXRef-1
PackageSupplier: Organization: The Tauri Programme in the Commons Conservancy
PackageHomePage: https://tauri.app
PackageLicenseDeclared: Apache-2.0
PackageLicenseDeclared: MIT
PackageCopyrightText: 2020-2022, The Tauri Programme in the Commons Conservancy
PackageSummary: <text>Menu Utilities for Desktop Applications.
                </text>
PackageComment: <text>The package includes the following libraries; see
Relationship information.
                </text>
Created: 2022-12-05T09:00:00Z
PackageDownloadLocation: git://github.com/tauri-apps/muda
PackageDownloadLocation: git+https://github.com/tauri-apps/muda.git
PackageDownloadLocation: git+ssh://github.com/tauri-apps/muda.git
Creator: Person: Daniel Thompson-Yvetot
~~~

### tray-icon 0.24.1：LICENSE.spdx

~~~text
SPDXVersion: SPDX-2.1
DataLicense: CC0-1.0
PackageName: tray-icon
DataFormat: SPDXRef-1
PackageSupplier: Organization: The Tauri Programme in the Commons Conservancy
PackageHomePage: https://tauri.app
PackageLicenseDeclared: Apache-2.0
PackageLicenseDeclared: MIT
PackageCopyrightText: 2020-2022, The Tauri Programme in the Commons Conservancy
PackageSummary: <text>Create tray icons for desktop applications.
                </text>
PackageComment: <text>The package includes the following libraries; see
Relationship information.
                </text>
Created: 2022-12-05T09:00:00Z
PackageDownloadLocation: git://github.com/tauri-apps/tray-icon
PackageDownloadLocation: git+https://github.com/tauri-apps/tray-icon.git
PackageDownloadLocation: git+ssh://github.com/tauri-apps/tray-icon.git
Creator: Person: Daniel Thompson-Yvetot
~~~

### window-vibrancy 0.6.0：LICENSE.spdx

~~~text
SPDXVersion: SPDX-2.1
DataLicense: CC0-1.0
PackageName: window-vibrancy
DataFormat: SPDXRef-1
PackageSupplier: Organization: The Tauri Programme in the Commons Conservancy
PackageHomePage: https://tauri.app
PackageLicenseDeclared: Apache-2.0
PackageLicenseDeclared: MIT
PackageCopyrightText: 2020-2022, The Tauri Programme in the Commons Conservancy
PackageSummary: <text>Make your windows vibrant.
                </text>
PackageComment: <text>The package includes the following libraries; see
Relationship information.
                </text>
Created: 2020-05-20T09:00:00Z
PackageDownloadLocation: git://github.com/tauri-apps/window-vibrancy
PackageDownloadLocation: git+https://github.com/tauri-apps/window-vibrancy.git
PackageDownloadLocation: git+ssh://github.com/tauri-apps/window-vibrancy.git
Creator: Person: Daniel Thompson-Yvetot
~~~

### global-hotkey 0.8.0：LICENSE.spdx

~~~text
SPDXVersion: SPDX-2.1
DataLicense: CC0-1.0
PackageName: global-hotkey
DataFormat: SPDXRef-1
PackageSupplier: Organization: The Tauri Programme in the Commons Conservancy
PackageHomePage: https://tauri.app
PackageLicenseDeclared: Apache-2.0
PackageLicenseDeclared: MIT
PackageCopyrightText: 2020-2022, The Tauri Programme in the Commons Conservancy
PackageSummary: <text>Menu Utilities for Desktop Applications.
                </text>
PackageComment: <text>The package includes the following libraries; see
Relationship information.
                </text>
Created: 2022-12-05T09:00:00Z
PackageDownloadLocation: git://github.com/tauri-apps/global-hotkey
PackageDownloadLocation: git+https://github.com/tauri-apps/global-hotkey.git
PackageDownloadLocation: git+ssh://github.com/tauri-apps/global-hotkey.git
Creator: Person: Daniel Thompson-Yvetot
~~~

### tao 0.35.3：LICENSE.spdx

~~~text
SPDXVersion: SPDX-2.1
DataLicense: CC0-1.0
PackageName: tao
DataFormat: SPDXRef-1
PackageSupplier: Organization: The Tauri Programme in the Commons Conservancy
PackageHomePage: https://tauri.app
PackageLicenseDeclared: Apache-2.0
PackageCopyrightText: 2021-2023, The Tauri Programme in the Commons Conservancy
PackageSummary: <text>Tao is the official, rust-based window manager for Wry.
                </text>
PackageComment: <text>The package includes the following libraries; see
Relationship information.
                </text>
Created: 2020-05-20T09:00:00Z
PackageDownloadLocation: git://github.com/tauri-apps/tao
PackageDownloadLocation: git+https://github.com/tauri-apps/tao.git
PackageDownloadLocation: git+ssh://github.com/tauri-apps/tao.git
Creator: Person: Daniel Thompson-Yvetot
~~~

### wry 0.55.1：LICENSE.spdx

~~~text
SPDXVersion: SPDX-2.1
DataLicense: CC0-1.0
PackageName: wry
DataFormat: SPDXRef-1
PackageSupplier: Organization: The Tauri Programme in the Commons Conservancy
PackageHomePage: https://tauri.app
PackageLicenseDeclared: Apache-2.0
PackageLicenseDeclared: MIT
PackageCopyrightText: 2020-2023, The Tauri Programme in the Commons Conservancy
PackageSummary: <text>Wry is the official, rust-based webview
windowing service for Tauri.
                </text>
PackageComment: <text>The package includes the following libraries; see
Relationship information.
                </text>
Created: 2020-05-20T09:00:00Z
PackageDownloadLocation: git://github.com/tauri-apps/wry
PackageDownloadLocation: git+https://github.com/tauri-apps/wry.git
PackageDownloadLocation: git+ssh://github.com/tauri-apps/wry.git
Creator: Person: Daniel Thompson-Yvetot
~~~

### ring 0.17.14：LICENSE

~~~text
*ring* uses an "ISC" license, like BoringSSL used to use, for new code
files. See LICENSE-other-bits for the text of that license.

See LICENSE-BoringSSL for code that was sourced from BoringSSL under the
Apache 2.0 license. Some code that was sourced from BoringSSL under the ISC
license. In each case, the license info is at the top of the file.

See src/polyfill/once_cell/LICENSE-APACHE and src/polyfill/once_cell/LICENSE-MIT
for the license to code that was sourced from the once_cell project.
~~~

### typenum 1.19.0：LICENSE

~~~text
MIT OR Apache-2.0
~~~

### encode_unicode 1.0.0：AUTHORS.md

~~~text
# The encode_unicode Developers

* Torbjørn Birch Moltu
* Aljoscha Meyer
~~~

### BSD-2-Clause（SPDX 标准文本，包里没带）

用在：Inflector 0.11.4。版权行见下表。

~~~text
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
~~~

## 包里没带许可证文件的

这些包的发布包里找不到对应许可证的文件（或者没写许可证），版权行按包的作者字段补；许可证正文见上面同类的全文。

| 包 | 版本 | 许可证表达式 | 缺的文本 | 作者（当版权人） | 仓库 |
| --- | --- | --- | --- | --- | --- |
| earshot | 1.2.2 | MIT OR Apache-2.0 | MIT | Carson M | <https://github.com/pykeio/earshot> |
| ferrous-opencc | 0.2.3 | Apache-2.0 | Apache-2.0 | apoint123 | <https://github.com/apoint123/ferrous-opencc> |
| objc2 | 0.6.4 | MIT | MIT | Mads Marquart | <https://github.com/madsmtm/objc2> |
| objc2-app-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-foundation | 0.3.2 | MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-service-management | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| rusqlite_migration | 2.3.0 | Apache-2.0 | Apache-2.0 | Clément Joly | <https://github.com/cljoly/rusqlite_migration> |
| specta | 2.0.0-rc.22 | MIT | MIT | Oscar Beaumont | <https://github.com/oscartbeaumont/specta> |
| specta-typescript | 0.0.9 | MIT | MIT | Oscar Beaumont | <https://github.com/oscartbeaumont/specta> |
| symphonia | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| tauri-specta | 2.0.0-rc.21 | MIT | MIT | Oscar Beaumont | <https://github.com/oscartbeaumont/tauri-specta> |
| whatlang | 0.16.4 | MIT | MIT | Serhii Potapov | <https://github.com/greyblake/whatlang-rs> |
| ferrous-opencc-compiler | 0.1.0 | Apache-2.0 | Apache-2.0 | — | <https://crates.io/crates/ferrous-opencc-compiler> |
| block2 | 0.6.2 | MIT | MIT | Mads Marquart | <https://github.com/madsmtm/objc2> |
| objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-core-graphics | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| dasp_sample | 0.11.0 | MIT OR Apache-2.0 | MIT | mitchmindtree | <https://github.com/rustaudio/sample> |
| objc2-av-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-core-audio | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-encode | 4.1.0 | MIT | MIT | Mads Marquart | <https://github.com/madsmtm/objc2> |
| objc2-exception-helper | 0.1.1 | Zlib OR Apache-2.0 OR MIT | MIT | Mads Marquart | <https://github.com/madsmtm/objc2> |
| objc2-cloud-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-core-data | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-core-image | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-core-text | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-core-video | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-quartz-core | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-security | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| dispatch | 0.2.0 | MIT | MIT | Steven Sheldon | <http://github.com/SSheldon/rust-dispatch> |
| realfft | 3.5.0 | MIT | MIT | HEnquist | <https://github.com/HEnquist/realfft> |
| specta-macros | 2.0.0-rc.18 | MIT | MIT | Oscar Beaumont | <https://github.com/oscartbeaumont/specta> |
| specta-serde | 0.0.9 | MIT | MIT | Oscar Beaumont | <https://github.com/oscartbeaumont/specta> |
| jieba-rs | 0.11.0 | MIT | MIT | — | <https://github.com/messense/jieba-rs> |
| symphonia-bundle-flac | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-bundle-mp3 | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-aac | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov、Kostya Shishkov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-adpcm | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov、Johannes Hackel | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-alac | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-pcm | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-codec-vorbis | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-core | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-isomp4 | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-mkv | 0.5.5 | MPL-2.0 | MPL-2.0 | Dariusz Niedoba | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-ogg | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| symphonia-format-riff | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov、dedobbin | <https://github.com/pdeljanov/Symphonia> |
| symphonia-metadata | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| objc2-web-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| macos-accessibility-client | 0.0.1 | MIT OR Apache-2.0 | MIT | Lucas Jenß | <https://github.com/next-slide-please/macos-accessibility-client> |
| tauri-specta-macros | 2.0.0-rc.16 | MIT | MIT | Oscar Beaumont | <https://github.com/oscartbeaumont/tauri-specta> |
| dispatch2 | 0.3.0 | Zlib OR Apache-2.0 OR MIT | MIT | Mads Marquart、Mary | <https://github.com/madsmtm/objc2> |
| objc2-metal | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-audio-toolbox | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| objc2-core-audio-types | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| block | 0.1.6 | MIT | MIT | Steven Sheldon | <http://github.com/SSheldon/rust-block> |
| Inflector | 0.11.4 | BSD-2-Clause | BSD-2-Clause | Josh Teeter | <https://github.com/whatisinternet/inflector> |
| jieba-macros | 0.11.0 | MIT | MIT | — | <https://github.com/messense/jieba-rs> |
| symphonia-utils-xiph | 0.5.5 | MPL-2.0 | MPL-2.0 | Philip Deljanov | <https://github.com/pdeljanov/Symphonia> |
| brotli | 8.0.2 | BSD-3-Clause AND MIT | BSD-3-Clause | Daniel Reiter Horn、The Brotli Authors | <https://github.com/dropbox/rust-brotli> |
| objc2-osa-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT | MIT | — | <https://github.com/madsmtm/objc2> |
| malloc_buf | 0.0.6 | MIT | MIT | Steven Sheldon | <https://github.com/SSheldon/malloc_buf> |
| fax | 0.2.6 | MIT | MIT | Sebastian K | <https://github.com/pdf-rs/fax> |
| zune-jpeg | 0.4.21 | MIT OR Apache-2.0 OR Zlib | MIT | caleb | <https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg> |
| alloc-stdlib | 0.2.2 | BSD-3-Clause | BSD-3-Clause | Daniel Reiter Horn | <https://github.com/dropbox/rust-alloc-no-stdlib> |
| selectors | 0.36.1 | MPL-2.0 | MPL-2.0 | The Servo Project Developers | <https://github.com/servo/stylo> |
| mac | 0.1.1 | MIT/Apache-2.0 | MIT | Jonathan Reem | <https://github.com/reem/rust-mac> |
| match_token | 0.1.0 | MIT OR Apache-2.0 | MIT | — | <https://github.com/servo/html5ever> |
| selectors | 0.24.0 | MPL-2.0 | MPL-2.0 | The Servo Project Developers | <https://github.com/servo/servo> |
| unic-ucd-ident | 0.9.0 | MIT/Apache-2.0 | MIT | The UNIC Project Developers | <https://github.com/open-i18n/rust-unic/> |
| fax_derive | 0.2.0 | MIT | MIT | Sebastian K | <https://github.com/pdf-rs/fax> |
| zune-core | 0.4.12 | MIT OR Apache-2.0 OR Zlib | MIT | — | <https://github.com/etemesi254/zune-image/tree/dev/zune-core> |
| phf | 0.10.1 | MIT | MIT | Steven Fackler | <https://github.com/sfackler/rust-phf> |
| fxhash | 0.2.1 | Apache-2.0/MIT | MIT | cbreeden | <https://github.com/cbreeden/fxhash> |
| phf | 0.8.0 | MIT | MIT | Steven Fackler | <https://github.com/sfackler/rust-phf> |
| unic-char-property | 0.9.0 | MIT/Apache-2.0 | MIT | The UNIC Project Developers | <https://github.com/open-i18n/rust-unic/> |
| unic-char-range | 0.9.0 | MIT/Apache-2.0 | MIT | The UNIC Project Developers | <https://github.com/open-i18n/rust-unic/> |
| unic-ucd-version | 0.9.0 | MIT/Apache-2.0 | MIT | The UNIC Project Developers | <https://github.com/open-i18n/rust-unic/> |
| phf_macros | 0.10.0 | MIT | MIT | Steven Fackler | <https://github.com/sfackler/rust-phf> |
| phf_shared | 0.10.0 | MIT | MIT | Steven Fackler | <https://github.com/sfackler/rust-phf> |
| convert_case | 0.4.0 | MIT | MIT | David Purdum | <https://github.com/rutrum/convert-case> |
| phf_shared | 0.8.0 | MIT | MIT | Steven Fackler | <https://github.com/sfackler/rust-phf> |
| unic-common | 0.9.0 | MIT/Apache-2.0 | MIT | The UNIC Project Developers | <https://github.com/open-i18n/rust-unic/> |
| phf_generator | 0.10.0 | MIT | MIT | Steven Fackler | <https://github.com/sfackler/rust-phf> |
| webview2-com | 0.38.2 | MIT | MIT | — | <https://github.com/wravery/webview2-rs> |
| webview2-com-macros | 0.8.1 | MIT | MIT | — | <https://github.com/wravery/webview2-rs> |
| webview2-com-sys | 0.38.2 | MIT | MIT | — | <https://github.com/wravery/webview2-rs> |
| clipboard-win | 5.4.1 | BSL-1.0 | BSL-1.0 | Douman | <https://github.com/DoumanAsh/clipboard-win> |
| uniffi | 0.33.0 | MPL-2.0 | MPL-2.0 | — | <https://github.com/mozilla/uniffi-rs> |
| uniffi_core | 0.33.0 | MPL-2.0 | MPL-2.0 | — | <https://github.com/mozilla/uniffi-rs> |
| uniffi_macros | 0.33.0 | MPL-2.0 | MPL-2.0 | — | <https://github.com/mozilla/uniffi-rs> |
| uniffi_pipeline | 0.33.0 | MPL-2.0 | MPL-2.0 | — | <https://github.com/mozilla/uniffi-rs> |
| uniffi_internal_macros | 0.33.0 | MPL-2.0 | MPL-2.0 | — | <https://github.com/mozilla/uniffi-rs> |
| uniffi_meta | 0.33.0 | MPL-2.0 | MPL-2.0 | — | <https://github.com/mozilla/uniffi-rs> |

## 只在编译时用的（build-dependencies 及其依赖，以及 `cargo tree -e normal` 里没有、只是 `cargo metadata` 特性并集带出来的包；都不进发布包）

| 包 | 版本 | 许可证表达式 | 用在 | 仓库 |
| --- | --- | --- | --- | --- |
| ahash | 0.7.8 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/tkaitchuck/ahash> |
| askama | 0.16.1 | MIT OR Apache-2.0 | iOS | <https://github.com/askama-rs/askama> |
| askama_derive | 0.16.1 | MIT OR Apache-2.0 | iOS | <https://github.com/askama-rs/askama> |
| askama_macros | 0.16.1 | MIT OR Apache-2.0 | iOS | <https://github.com/askama-rs/askama> |
| askama_parser | 0.16.1 | MIT OR Apache-2.0 | iOS | <https://github.com/askama-rs/askama> |
| async-trait | 0.1.89 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/async-trait> |
| autocfg | 1.5.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/cuviper/autocfg> |
| autocfg | 1.5.1 | Apache-2.0 OR MIT | iOS | <https://github.com/cuviper/autocfg> |
| basic-toml | 0.1.10 | MIT OR Apache-2.0 | iOS | <https://github.com/dtolnay/basic-toml> |
| bitvec | 1.0.1 | MIT | macOS、Windows | <https://github.com/bitvecto-rs/bitvec> |
| borsh | 1.6.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/near/borsh-rs> |
| borsh-derive | 1.6.0 | Apache-2.0 | macOS、Windows | <https://github.com/near/borsh-rs> |
| built | 0.7.7 | MIT | macOS、Windows、iOS | <https://github.com/lukaslueg/built> |
| bumpalo | 3.20.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/fitzgen/bumpalo> |
| bytecheck | 0.6.12 | MIT | macOS、Windows | <https://github.com/djkoloski/bytecheck> |
| bytecheck_derive | 0.6.12 | MIT | macOS、Windows | <https://github.com/djkoloski/bytecheck> |
| cargo_toml | 0.22.3 | Apache-2.0 OR MIT | macOS、Windows | <https://gitlab.com/lib.rs/cargo_toml> |
| cast | 0.3.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/japaric/cast.rs> |
| cbindgen | 0.29.2 | MPL-2.0 | macOS、Windows | <https://github.com/mozilla/cbindgen> |
| cc | 1.2.56 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/cc-rs> |
| cc | 1.12.0 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/cc-rs> |
| cfg_aliases | 0.2.1 | MIT | macOS、Windows | <https://github.com/katharostech/cfg_aliases> |
| cmake | 0.1.57 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/cmake-rs> |
| codespan-reporting | 0.13.1 | Apache-2.0 | iOS | <https://github.com/brendanzab/codespan> |
| cookie_store | 0.22.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/pfernie/cookie_store> |
| document-features | 0.2.12 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/slint-ui/document-features> |
| dtor | 0.3.0 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/mmastrac/rust-ctor> |
| dtor-proc-macro | 0.0.6 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/mmastrac/rust-ctor> |
| embed-resource | 3.0.6 | MIT | macOS、Windows | <https://github.com/nabijaczleweli/rust-embed-resource> |
| find-msvc-tools | 0.1.9 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/cc-rs> |
| find-msvc-tools | 0.1.16 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/cc-rs> |
| funty | 2.0.0 | MIT | macOS、Windows | <https://github.com/myrrlyn/funty> |
| getrandom | 0.1.16 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/getrandom> |
| glob | 0.3.4 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/glob> |
| goblin | 0.8.2 | MIT | iOS | <https://github.com/m4b/goblin> |
| hex | 0.4.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/KokaKiwi/rust-hex> |
| js-sys | 0.3.87 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/js-sys> |
| libm | 0.2.16 | MIT | macOS、Windows | <https://github.com/rust-lang/compiler-builtins> |
| litrs | 1.0.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/LukasKalbertodt/litrs> |
| minimal-lexical | 0.2.1 | MIT/Apache-2.0 | iOS | <https://github.com/Alexhuszagh/minimal-lexical> |
| nom | 7.1.3 | MIT | iOS | <https://github.com/Geal/nom> |
| nu-ansi-term | 0.50.3 | MIT | macOS、Windows | <https://github.com/nushell/nu-ansi-term> |
| objc2-io-surface | 0.3.2 | Zlib OR Apache-2.0 OR MIT | macOS | <https://github.com/madsmtm/objc2> |
| oorandom | 11.1.5 | MIT | macOS、Windows | <https://hg.sr.ht/~icefox/oorandom> |
| phf_codegen | 0.13.1 | MIT | macOS、Windows | <https://github.com/rust-phf/rust-phf> |
| phf_codegen | 0.11.3 | MIT | macOS、Windows | <https://github.com/rust-phf/rust-phf> |
| phf_codegen | 0.8.0 | MIT | macOS、Windows | <https://github.com/sfackler/rust-phf> |
| phf_generator | 0.11.3 | MIT | macOS、Windows | <https://github.com/rust-phf/rust-phf> |
| phf_generator | 0.8.0 | MIT | macOS、Windows | <https://github.com/sfackler/rust-phf> |
| pkg-config | 0.3.32 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-lang/pkg-config-rs> |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 | iOS | <https://github.com/rust-lang/pkg-config-rs> |
| plain | 0.2.3 | MIT/Apache-2.0 | iOS | <https://github.com/randomites/plain> |
| proc-macro-crate | 3.4.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/bkchr/proc-macro-crate> |
| ptr_meta | 0.1.4 | MIT | macOS、Windows | <https://github.com/djkoloski/ptr_meta> |
| ptr_meta_derive | 0.1.4 | MIT | macOS、Windows | <https://github.com/djkoloski/ptr_meta> |
| radium | 0.7.0 | MIT | macOS、Windows | <https://github.com/bitvecto-rs/radium> |
| rand | 0.7.3 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/rand> |
| rand_chacha | 0.2.2 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/rand> |
| rand_core | 0.5.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/rand> |
| rand_pcg | 0.2.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rust-random/rand> |
| ref-cast | 1.0.25 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/ref-cast> |
| ref-cast-impl | 1.0.25 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/dtolnay/ref-cast> |
| rend | 0.4.2 | MIT | macOS、Windows | <https://github.com/djkoloski/rend> |
| rkyv | 0.7.46 | MIT | macOS、Windows | <https://github.com/rkyv/rkyv> |
| rkyv_derive | 0.7.46 | MIT | macOS、Windows | <https://github.com/rkyv/rkyv> |
| rustc_version | 0.4.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/djc/rustc-version-rs> |
| schemars | 1.2.1 | MIT | macOS、Windows | <https://github.com/GREsau/schemars> |
| schemars | 0.9.0 | MIT | macOS、Windows | <https://github.com/GREsau/schemars> |
| scroll | 0.12.0 | MIT | iOS | <https://github.com/m4b/scroll> |
| scroll_derive | 0.12.1 | MIT | iOS | <https://github.com/m4b/scroll> |
| seahash | 4.1.0 | MIT | macOS、Windows | <https://gitlab.redox-os.org/redox-os/seahash> |
| shlex | 1.3.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/comex/rust-shlex> |
| shlex | 2.0.1 | MIT OR Apache-2.0 | iOS | <https://github.com/comex/rust-shlex> |
| simdutf8 | 0.1.5 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rusticstuff/simdutf8> |
| smawk | 0.3.3 | MIT | iOS | <https://github.com/mgeisler/smawk> |
| string_cache_codegen | 0.5.4 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/servo/string-cache> |
| string_cache_codegen | 0.6.1 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/servo/string-cache> |
| tap | 1.0.1 | MIT | macOS、Windows | <https://github.com/myrrlyn/tap> |
| target-lexicon | 0.13.6 | Apache-2.0 WITH LLVM-exception | iOS | <https://github.com/bytecodealliance/target-lexicon> |
| tauri-build | 2.6.3 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/tauri> |
| tauri-plugin | 2.5.3 | Apache-2.0 OR MIT | macOS、Windows | <https://github.com/tauri-apps/tauri> |
| tauri-winres | 0.3.5 | MIT | macOS、Windows | <https://github.com/tauri-apps/winres> |
| termcolor | 1.4.1 | Unlicense OR MIT | iOS | <https://github.com/BurntSushi/termcolor> |
| textwrap | 0.16.4 | MIT | iOS | <https://github.com/mgeisler/textwrap> |
| tinyvec | 1.10.0 | Zlib OR Apache-2.0 OR MIT | macOS、Windows | <https://github.com/Lokathor/tinyvec> |
| tinyvec_macros | 0.1.1 | MIT OR Apache-2.0 OR Zlib | macOS、Windows | <https://github.com/Soveu/tinyvec_macros> |
| toml_edit | 0.23.10+spec-1.0.0 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/toml-rs/toml> |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 | iOS | <https://github.com/unicode-rs/unicode-width> |
| uniffi_bindgen | 0.33.0 | MPL-2.0 | iOS | <https://github.com/mozilla/uniffi-rs> |
| uniffi_parse_rs | 0.33.0 | MPL-2.0 | iOS | <https://github.com/mozilla/uniffi-rs> |
| uniffi_udl | 0.33.0 | MPL-2.0 | iOS | <https://github.com/mozilla/uniffi-rs> |
| vcpkg | 0.2.15 | MIT/Apache-2.0 | macOS、Windows、iOS | <https://github.com/mcgoo/vcpkg-rs> |
| version_check | 0.9.5 | MIT/Apache-2.0 | macOS、Windows、iOS | <https://github.com/SergioBenitez/version_check> |
| vswhom | 0.1.0 | MIT | Windows | <https://github.com/nabijaczleweli/vswhom.rs> |
| vswhom-sys | 0.1.3 | MIT | Windows | <https://github.com/nabijaczleweli/vswhom-sys.rs> |
| wasm-bindgen | 0.2.110 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen> |
| wasm-bindgen-futures | 0.4.60 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/futures> |
| wasm-bindgen-macro | 0.2.110 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro> |
| wasm-bindgen-macro-support | 0.2.110 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/macro-support> |
| wasm-bindgen-shared | 0.2.110 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen/tree/master/crates/shared> |
| wasm-bindgen-test | 0.3.60 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen> |
| wasm-bindgen-test-macro | 0.3.60 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/wasm-bindgen/wasm-bindgen> |
| wasm-bindgen-test-shared | 0.2.110 | MIT OR Apache-2.0 | macOS、Windows | <https://github.com/rustwasm/wasm-bindgen/tree/master/crates/test-shared> |
| weedle2 | 5.0.0 | MIT | iOS | <https://github.com/mozilla/uniffi-rs> |
| wyz | 0.5.1 | MIT | macOS、Windows | <https://github.com/myrrlyn/wyz> |
