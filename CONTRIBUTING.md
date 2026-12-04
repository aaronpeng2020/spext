# 参与 SPEXT

感谢你愿意参与 SPEXT！SPEXT 是开源的 AI 输入助手，桌面端 Fork 自 [Handy](https://github.com/cjpais/Handy)，iPhone 端的听写底层来自 [hex](https://github.com/anomalyco/hex)。

> 这份文件替换了 Handy 上游的 CONTRIBUTING.md（Handy 的功能冻结、Discussions 等流程只针对 Handy 仓库）。**请不要把 SPEXT 的问题提到 Handy 或 hex 的仓库。**

## 报告问题

- Bug 和功能建议：在本仓库的 [Issues](https://github.com/aaronpeng2020/spext/issues) 提。请写清楚系统和版本、SPEXT 版本（「关于」页）、复现步骤；日志在「关于 → 日志目录」，贴之前请确认里面没有你不想公开的文字。
- **安全漏洞不要公开提 Issue**，见 [SECURITY.md](SECURITY.md)。

## 开发

先读 [CLAUDE.md](CLAUDE.md)（目录结构、构建和测试命令、代码约定）和 [docs/PLAN.md](docs/PLAN.md)。平台的构建细节见 [BUILD.md](BUILD.md)。

```bash
bun install
bash crates/spext-llm/build-llama-server.sh   # 可选：本机内置 LLM 用的 llama-server
bun run tauri dev
```

提交前至少跑：

```bash
bun run build && bun run lint && bun run format:check && bun run check:translations && bun run test:spext
cd src-tauri && cargo test && cargo clippy
```

改到哪个 crate 就跑那个 crate 的 `cargo test`（命令见 CLAUDE.md）。

## 几条规矩

- **和上游 Handy 共存**：SPEXT 自己的代码写在新文件和新目录里（`src/spext/`、`src-tauri/src/spext/`、`crates/` 等），改上游文件只加调用点，并在 [docs/upstream.md](docs/upstream.md) 登记。不改 crate 名、模块名里的 `handy`。
- **用户看得见的文字都走 i18n**：先加英文键，再补其他语言（`bun run check:translations`）。SPEXT 自己的文字在 `src/spext/locales/`。
- **隐私**：不加任何统计、遥测、崩溃上报；会联网的功能必须是用户自己打开的，并更新 [docs/privacy.md](docs/privacy.md)。
- **密钥**：API Key、同步密钥只能放系统安全存储（`spext::secrets`、`spext::sync::secret`），不能写进设置文件或日志。
- 提交信息用约定式前缀（`feat:`、`fix:`、`docs:`、`refactor:`、`chore:`）。
- 翻译贡献见 [CONTRIBUTING_TRANSLATIONS.md](CONTRIBUTING_TRANSLATIONS.md)（Handy 上游的说明，流程同样适用）。

## 许可

提交到本仓库的代码按 [MIT](LICENSE) 许可发布。新增第三方依赖时，确认许可证和 MIT 分发兼容（不要 GPL / AGPL），并重新生成 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)：`bun scripts/spext/third-party-licenses.ts`。
