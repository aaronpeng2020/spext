<p align="center">
  <img src="assets/brand/app-icon.svg" width="112" alt="SPEXT" />
</p>

<h1 align="center">SPEXT</h1>

<p align="center">An open-source AI input assistant: speak to type, and get suggestions while you type. Everything runs on your device by default.</p>

<p align="center">
  <a href="README.md">中文</a> · English · <a href="https://www.spext.ai/">Website</a> · <a href="docs/user-guide.md">User guide (Chinese)</a>
</p>

---

SPEXT is an input assistant for macOS, Windows and iPhone. Hold a shortcut and speak; release it and the text is typed where your cursor is. While you type in any text field, it suggests a continuation in grey based on how you write, and Tab accepts it. It is built for people who speak **Chinese or mix Chinese and English**, and it learns from your corrections.

> **This is a beta (2.0.0-beta.1).** Nothing has been released yet; the platform status below says honestly how far each platform has been verified.

## Features

- **Dictation**: on-device speech recognition (Qwen3-ASR, SenseVoice, Whisper and more), accurate on mixed Chinese and English; optional cloud recognition.
- **Clean-up**: an LLM removes filler words, fixes word order and punctuation, falls back to the original if it changes the meaning, and one shortcut pastes the original. Use the built-in on-device model or your own cloud provider.
- **Modes**: each mode has its own shortcut and prompt, e.g. "Dictate", "Dictate & Correct", "speak Chinese, type English".
- **Personal lexicon and learning**: names and terms are matched by pinyin to fix homophones; words you correct in your history are remembered and fixed next time.
- **Autocomplete**: grey suggestions while typing in other apps, accepted with Tab (macOS; experimental on Windows).
- **Translation**: translate as you dictate, or select text and press a shortcut to replace it with a translation.
- **Sync**: history, lexicon, corrections and modes sync across devices with end-to-end encryption; the server only stores ciphertext (you host the server).
- **iPhone keyboard**: dictate inside the keyboard with on-device recognition, correction, translation and English suggestions (in development, not on the App Store).

## Download and install

The first beta is [2.0.0-beta.1](https://github.com/aaronpeng2020/spext/releases/tag/v2.0.0-beta.1) (2026-12-04, unsigned). It is marked as a pre-release, so "Latest" on the [Releases](https://github.com/aaronpeng2020/spext/releases) page is still the discontinued v1.0.5; make sure you pick the right one.

| Platform                         | Installer                               |
| -------------------------------- | --------------------------------------- |
| macOS (Apple silicon, macOS 11+) | `SPEXT_<version>_macos-arm64.dmg`       |
| Windows 10 / 11 (x64)            | `SPEXT_<version>_windows-x64-setup.exe` |
| iPhone                           | Not yet, see platform status            |

**Unsigned builds**: installers with `_unsigned` in the name are not notarized by Apple or code-signed for Windows.

- On macOS the first launch says the developer cannot be verified. Open System Settings → Privacy & Security and click "Open Anyway", or run `xattr -dr com.apple.quarantine /Applications/SPEXT.app`.
- On Windows, SmartScreen shows "Windows protected your PC". Click "More info" → "Run anyway".
- Check the download against `SHA256SUMS.txt` on the release page.

There is no Intel Mac build for now (the built-in LLM only runs on the CPU there and is too slow); you can build from source.

## Quick start

1. Open SPEXT and grant **Microphone** and **Accessibility** access when asked (Accessibility is used to type into other apps).
2. Download the recommended speech model (Qwen3-ASR for Chinese; if the download fails you can switch to a mirror in China).
3. Hold the default shortcut, speak, release. For automatic clean-up, choose the "Dictate & Correct" mode and either download the built-in LLM or enter an API key for a cloud provider (API keys are stored in the system keychain).
4. More in the [user guide](docs/user-guide.md) (Chinese).

## Privacy

- **On-device by default**: recognition, correction with the built-in LLM, autocomplete, lexicon and history stay on your computer.
- **Only features you turn on use the network**: cloud LLM / cloud recognition (audio or text goes to the provider you configured), sync (only ciphertext, to a server you host), model downloads (from Hugging Face or the mirror you choose).
- **SPEXT collects nothing**: no analytics, no crash reporting, no telemetry. Automatic updates are currently off.
- See the [privacy notice](docs/privacy.md).

## Platform status

| Platform                  | Status                                                                                                                                                                                                                                                                                 |
| ------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **macOS (Apple silicon)** | Main platform; development and automated tests happen here. Not yet fully tried on real use: autocomplete, selection translation and "fix last" across real apps, and sync between two computers still need hands-on testing (see the [release checklist](docs/release-checklist.md)). |
| **Windows x64**           | Builds and installs; automated tests run on GitHub Actions Windows VMs. **Not yet fully tried on a real PC.** Autocomplete is **experimental** and only verified in a few apps such as Notepad.                                                                                        |
| **iPhone**                | App and keyboard verified in the **simulator** only; no device testing, no TestFlight.                                                                                                                                                                                                 |
| Intel Mac, Linux          | No installers. Linux uses Handy's code and can be built from source, but we don't test it.                                                                                                                                                                                             |

## Build from source

You need Rust stable and [Bun](https://bun.sh/); see [BUILD.md](BUILD.md) for platform details.

```bash
bun install
bash crates/spext-llm/build-llama-server.sh   # llama-server for the built-in LLM (.ps1 on Windows)
bun run tauri dev                             # development
bash scripts/spext/check-release-resources.sh source   # check required resources before packaging
bun run tauri build                           # package
```

iOS: see [ios/README.md](ios/README.md). Release process: [docs/release-checklist.md](docs/release-checklist.md).

## Documentation

Most documents are in Chinese: [user guide](docs/user-guide.md), [privacy](docs/privacy.md) (Chinese and English), [sync setup](docs/sync-setup.md), [changelog](CHANGELOG.md), [plan](docs/PLAN.md), [release checklist](docs/release-checklist.md), [upstream](docs/upstream.md), [contributing](CONTRIBUTING.md), [security](SECURITY.md), [third-party notices](THIRD_PARTY_NOTICES.md).

## Acknowledgements

- The SPEXT desktop app is a fork of [Handy](https://github.com/cjpais/Handy) by CJ Pais (MIT); this repository keeps Handy's commit history.
- The iPhone dictation layer comes from [hex](https://github.com/anomalyco/hex) (MIT).
- Thanks also to [llama.cpp](https://github.com/ggml-org/llama.cpp), ggml, Whisper, Qwen, SenseVoice, Silero VAD, jieba and others; see the [third-party notices](THIRD_PARTY_NOTICES.md).

**SPEXT is not an official version of Handy or hex** and is not affiliated with or endorsed by their authors. Handy's name and icons are not covered by its open-source license; SPEXT uses its own name and icons.

## Old version (v1)

v1 was a Windows dictation tool built on the OpenAI Whisper API (C# / WPF). It was archived in December 2026 and is no longer maintained: source on the [`legacy/v1` branch](https://github.com/aaronpeng2020/spext/tree/legacy/v1), last installer v1.0.5 on [Releases](https://github.com/aaronpeng2020/spext/releases).

## License

[MIT](LICENSE), keeping Handy's original copyright notice. Licenses of third-party components and models: [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
