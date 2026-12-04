import type { TFunction } from "i18next";
import { platform } from "@tauri-apps/plugin-os";
import type { NoticeCode } from "@/bindings";

interface NoticeDisplay {
  title: string;
  // Without one, the Live overlay shows the notice's detail instead.
  explanation?: (t: TFunction) => string;
}

// See "Error notices" in AGENTS.md for how to add a code.
const NOTICE_DISPLAY: Record<NoticeCode, NoticeDisplay> = {
  TranscriptionFailed: {
    title: "errors.transcriptionFailedTitle",
  },
  PasteFailed: {
    title: "errors.pasteFailedTitle",
    explanation: (t) => t("errors.pasteFailed"),
  },
  PasteBlockedElevated: {
    title: "errors.pasteBlockedElevatedTitle",
    explanation: (t) => t("errors.pasteBlockedElevated"),
  },
  NoMicrophone: {
    title: "errors.noInputDeviceTitle",
    explanation: (t) => t("errors.noInputDevice"),
  },
  MicrophoneSilent: {
    title: "errors.microphoneSilentTitle",
    explanation: (t) => t("errors.microphoneSilent"),
  },
  MicPermissionDenied: {
    title: "errors.micPermissionDeniedTitle",
    explanation: (t) =>
      t(`errors.micPermissionDenied.${platform()}`, {
        defaultValue: t("errors.micPermissionDenied.generic"),
      }),
  },
  RecordingFailed: {
    title: "errors.recordingFailedTitle",
  },
  ModelLoadFailed: {
    title: "errors.modelLoadFailedTitle",
    explanation: (t) => t("errors.modelLoadFailed"),
  },
  NoModelSelected: {
    title: "errors.noModelSelectedTitle",
    explanation: (t) => t("errors.noModelSelected"),
  },
  PostProcessFailed: {
    title: "errors.postProcessFailedTitle",
    explanation: (t) => t("errors.postProcessFailed"),
  },
  FileTranscriptionFailed: {
    title: "errors.fileTranscriptionFailedTitle",
  },
  FilePostProcessFailed: {
    title: "errors.filePostProcessFailedTitle",
    explanation: (t) => t("errors.filePostProcessFailed"),
  },
  // SPEXT: online recognition (titles in src/spext/locales/)
  OnlineAsrFallback: {
    title: "spext.asr.notice.fallbackTitle",
    explanation: (t) => t("spext.asr.notice.fallback"),
  },
  OnlineAsrFailed: {
    title: "spext.asr.notice.failedTitle",
    explanation: (t) => t("spext.asr.notice.failed"),
  },
  FixLastCopied: {
    title: "spext.fixLast.notice.title",
    explanation: (t) => t("spext.fixLast.notice.explanation"),
  },
  // SPEXT: translation (M4)
  TranslationFailed: {
    title: "spext.translate.notice.voiceFailedTitle",
    explanation: (t) => t("spext.translate.notice.voiceFailed"),
  },
  TranslateCopied: {
    title: "spext.translate.notice.copiedTitle",
    explanation: (t) => t("spext.translate.notice.copied"),
  },
  TranslateFailed: {
    title: "spext.translate.notice.failedTitle",
    explanation: (t) => t("spext.translate.notice.failed"),
  },
  // SPEXT: sync (M5)
  SyncStopped: {
    title: "spext.sync.notice.stoppedTitle",
    explanation: (t) => t("spext.sync.notice.stopped"),
  },
  // SPEXT: API keys in secure storage (M7)
  ApiKeysUnavailable: {
    title: "spext.secrets.notice.unavailableTitle",
    explanation: (t) => t("spext.secrets.notice.unavailable"),
  },
};

export const noticeDisplay = (code: NoticeCode) => NOTICE_DISPLAY[code];
