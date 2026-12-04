# 安全策略 / Security Policy

## 报告漏洞

**请不要在公开的 Issue、讨论或 PR 里描述安全漏洞。**

请使用 GitHub 的**私密漏洞报告**：打开本仓库的 [Security → Report a vulnerability](https://github.com/aaronpeng2020/spext/security/advisories/new)，填写：

- 受影响的组件和版本（桌面端 macOS / Windows、iPhone 应用或键盘、同步服务端 `server/` 或 `server/workers/`）；
- 复现步骤或概念验证；
- 你判断的影响（例如：读到别人的同步数据、取得 API Key、在别的应用里执行输入）。

如果页面上没有「Report a vulnerability」按钮（私密报告还没打开），请开一个只写「有安全问题需要私下报告」、**不含任何细节**的 Issue，我们会打开私密报告后通知你。

我们会在 GitHub 上回复、确认和跟进修复，修复发布后在安全公告里致谢（如果你愿意）。

## 范围

- SPEXT 本仓库的代码：桌面应用、iPhone 应用和键盘、同步协议和参考服务端。
- 上游 Handy、hex、llama.cpp 等项目本身的漏洞请报给对应的项目；如果它影响 SPEXT，也欢迎同时告诉我们。
- 你自己配置的第三方服务（LLM、识别服务商、你自己部署的同步服务器的运行环境）不在范围内。

## 支持的版本

SPEXT 2 还在测试阶段，只修复最新的测试版。旧版 v1（`legacy/v1` 分支）已停止维护，不再修复。

---

## Reporting a vulnerability

**Please do not report security issues in public issues, discussions or pull requests.** Use GitHub's private vulnerability reporting: [Security → Report a vulnerability](https://github.com/aaronpeng2020/spext/security/advisories/new). Include the affected component and version, steps to reproduce, and the impact. We will respond on GitHub. Only the latest SPEXT 2 beta receives fixes; v1 is no longer maintained.
