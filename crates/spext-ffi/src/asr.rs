//! 线上识别（OpenAI 兼容的 `/audio/transcriptions`）：请求体、超时、返回解析都用 `spext-core::asr`，
//! 和桌面端（`src-tauri/src/spext/asr.rs`，docs/m1.md 工作包 6）是同一份逻辑。HTTP 由 Swift 的
//! `URLSession` 发（M6 工作包 3）。都是纯函数，任何线程都能调；编码 FLAC 要几十毫秒，不要在主线程调。

use spext_core::asr::{self as core, AudioFormat, TranscriptionRequest};

/// 一次线上识别要发的请求。
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct OnlineAsrRequest {
    /// `POST` 的地址（`{base}/audio/transcriptions`）
    pub url: String,
    /// `multipart/form-data; boundary=…`
    pub content_type: String,
    pub body: Vec<u8>,
    /// 实际上传的格式（`flac`，编码失败时退成 `wav`）
    pub format: String,
    /// 整个请求的时间上限（秒）：设置的秒数 + 音频长度的四分之一，最多 300
    pub timeout_secs: f64,
    /// 音频长度（秒）
    pub audio_secs: f64,
}

/// 线上识别的参数（对应桌面端 `AsrProvider` 里会影响请求的字段）。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct OnlineAsrConfig {
    /// 例如 `https://api.groq.com/openai/v1`，后面自动接 `/audio/transcriptions`
    pub base_url: String,
    pub model: String,
    /// 服务商配置里的语言；`None` 或空跟随 `app_language`；`auto` 不传
    pub language: Option<String>,
    /// 应用的识别语言（BCP 47，例如 `zh-CN`）
    pub app_language: String,
    /// 传给接口的 `prompt`
    pub prompt: String,
    /// 把这些词拼进 `prompt`（个人词库的高频词），总长不超过 200 字
    pub words: Vec<String>,
    /// `flac` 或 `wav`；不认识的当 `flac`
    pub audio_format: String,
    pub timeout_secs: u32,
}

/// 线上识别出错的原因代码（`timeout`、`connect`、`auth`、`not_found`、`too_large`、`rate_limited`、
/// `server`、`http`、`bad_response`、`not_configured`），和桌面端历史里的 `asr.error` 一样。
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum OnlineAsrError {
    Failed { reason: String, message: String },
}

impl std::fmt::Display for OnlineAsrError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed { reason, message } => write!(f, "{reason}: {message}"),
        }
    }
}

impl std::error::Error for OnlineAsrError {}

impl From<core::AsrError> for OnlineAsrError {
    fn from(e: core::AsrError) -> Self {
        Self::Failed {
            reason: e.reason().to_string(),
            message: e.to_string(),
        }
    }
}

/// 组装请求。`samples` 是 16 kHz 单声道 Float32；`boundary` 由调用方给（随机串，测试里可以固定）。
/// 地址或模型是空的报 `not_configured`。
#[uniffi::export]
pub fn online_asr_request(
    config: OnlineAsrConfig,
    samples: Vec<f32>,
    boundary: String,
) -> Result<OnlineAsrRequest, OnlineAsrError> {
    if config.base_url.trim().is_empty() || config.model.trim().is_empty() {
        return Err(core::AsrError::NotConfigured.into());
    }
    let requested = AudioFormat::parse(config.audio_format.trim()).unwrap_or(AudioFormat::Flac);
    let (audio, format) = core::encode(&samples, requested);
    let request = TranscriptionRequest {
        model: config.model.clone(),
        language: core::language_param(config.language.as_deref(), &config.app_language),
        prompt: core::build_prompt(&config.prompt, &config.words, true),
    };
    let body = core::multipart(&boundary, &request.fields(), format, &audio);
    let audio_secs = samples.len() as f32 / core::SAMPLE_RATE as f32;
    Ok(OnlineAsrRequest {
        url: core::endpoint(&config.base_url),
        content_type: body.content_type,
        body: body.body,
        format: format.as_str().to_string(),
        timeout_secs: core::timeout(config.timeout_secs, audio_secs).as_secs_f64(),
        audio_secs: audio_secs as f64,
    })
}

/// 解析返回：2xx 且正文是带 `text` 的 JSON 时返回文字（可以是空串：没听到说话），否则报原因。
#[uniffi::export]
pub fn online_asr_parse(status: u16, body: String) -> Result<String, OnlineAsrError> {
    Ok(core::parse_response(status, &body)?)
}

/// 录音几乎没有声音（不发请求，当没说话）。
#[uniffi::export]
pub fn audio_is_silent(samples: Vec<f32>) -> bool {
    core::is_silent(&samples)
}

/// 线上识别的默认超时（秒）和允许的范围，和桌面端一样。
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct OnlineAsrLimits {
    pub default_timeout_secs: u32,
    pub min_timeout_secs: u32,
    pub max_timeout_secs: u32,
}

#[uniffi::export]
pub fn online_asr_limits() -> OnlineAsrLimits {
    OnlineAsrLimits {
        default_timeout_secs: 10,
        min_timeout_secs: 2,
        max_timeout_secs: 120,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> OnlineAsrConfig {
        OnlineAsrConfig {
            base_url: "https://example.com/v1/".into(),
            model: "whisper-1".into(),
            language: None,
            app_language: "zh-CN".into(),
            prompt: "SPEXT".into(),
            words: vec!["会话".into()],
            audio_format: "wav".into(),
            timeout_secs: 10,
        }
    }

    #[test]
    fn builds_the_same_request_as_the_desktop() {
        let samples = vec![0.0f32; 16_000 * 8];
        let r = online_asr_request(config(), samples, "b".into()).unwrap();
        assert_eq!(r.url, "https://example.com/v1/audio/transcriptions");
        assert_eq!(r.content_type, "multipart/form-data; boundary=b");
        assert_eq!(r.format, "wav");
        assert!((r.audio_secs - 8.0).abs() < 1e-6);
        assert!((r.timeout_secs - 12.0).abs() < 1e-6);
        let body = String::from_utf8_lossy(&r.body);
        for part in [
            "name=\"model\"\r\n\r\nwhisper-1\r\n",
            "name=\"response_format\"\r\n\r\njson\r\n",
            "name=\"temperature\"\r\n\r\n0\r\n",
            "name=\"language\"\r\n\r\nzh\r\n",
            "name=\"prompt\"\r\n\r\nSPEXT 会话\r\n",
            "filename=\"audio.wav\"\r\nContent-Type: audio/wav",
        ] {
            assert!(body.contains(part), "missing {part:?} in {body}");
        }
        assert!(body.ends_with("\r\n--b--\r\n"));
    }

    #[test]
    fn flac_is_the_default_and_missing_fields_are_not_configured() {
        let mut c = config();
        c.audio_format = "".into();
        let r = online_asr_request(c, vec![0.1; 1600], "b".into()).unwrap();
        assert_eq!(r.format, "flac");
        let mut c = config();
        c.model = " ".into();
        match online_asr_request(c, vec![0.0; 16], "b".into()) {
            Err(OnlineAsrError::Failed { reason, .. }) => assert_eq!(reason, "not_configured"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_replies_and_errors() {
        assert_eq!(
            online_asr_parse(200, r#"{"text":" 你好 "}"#.into()).unwrap(),
            "你好"
        );
        let reason = |status, body: &str| match online_asr_parse(status, body.into()) {
            Err(OnlineAsrError::Failed { reason, .. }) => reason,
            Ok(t) => panic!("unexpected {t}"),
        };
        assert_eq!(reason(401, r#"{"error":{"message":"bad key"}}"#), "auth");
        assert_eq!(reason(429, ""), "rate_limited");
        assert_eq!(reason(503, "busy"), "server");
        assert_eq!(reason(200, "<html>"), "bad_response");
        assert!(audio_is_silent(vec![0.0; 100]));
        assert!(!audio_is_silent(vec![0.5; 100]));
        assert_eq!(online_asr_limits().default_timeout_secs, 10);
    }
}
