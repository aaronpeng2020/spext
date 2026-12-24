//! 线上识别：识别方式的解析、上传音频的编码、OpenAI 兼容转写接口的请求体和返回结果。
//!
//! 这里只有纯逻辑，请求由调用方用自己的 HTTP 客户端发（桌面端见
//! `src-tauri/src/spext/asr.rs`）。设计见 docs/m1.md 工作包 6。
//!
//! 一次线上识别：
//!
//! 1. [`resolve`] 按模式和全局设置决定用本地模型还是哪个线上服务商；
//! 2. [`encode`] 把 16 kHz 单声道采样编成 FLAC（或 WAV）；
//! 3. [`multipart`] 组装 `POST {base}/audio/transcriptions` 的请求体，字段见 [`TranscriptionRequest`]；
//! 4. [`parse_response`] 把返回的状态码和正文变成文本或 [`AsrError`]。

use std::fmt;
use std::time::Duration;

/// Handy 录音的采样率（单声道）。
pub const SAMPLE_RATE: u32 = 16_000;

/// 识别方式在设置里的写法：`"local"`、`"online:<服务商 id>"`。
pub const LOCAL: &str = "local";
pub const ONLINE_PREFIX: &str = "online:";

/// 一次输入用什么识别。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Handy 的本地模型（全局选中的那个）。
    Local,
    /// 线上服务商（id）。
    Online(String),
}

impl Route {
    /// 设置里的写法。
    pub fn to_setting(&self) -> String {
        match self {
            Route::Local => LOCAL.to_string(),
            Route::Online(id) => format!("{ONLINE_PREFIX}{id}"),
        }
    }
}

/// 解析设置里的写法；空、`None` 或认不出来的返回 `None`（= 跟随上一级）。
pub fn parse_route(value: Option<&str>) -> Option<Route> {
    let value = value?.trim();
    if value == LOCAL {
        return Some(Route::Local);
    }
    let id = value.strip_prefix(ONLINE_PREFIX)?.trim();
    (!id.is_empty()).then(|| Route::Online(id.to_string()))
}

/// 这次输入的识别方式。
///
/// - 模式指定了就用模式的（`None` 跟随全局）；
/// - 引用的服务商已经不存在：模式的按跟随全局处理，全局的按本地处理；
/// - 还没同意过「音频会发给线上服务」时一律本地。
pub fn resolve(
    mode_choice: Option<&str>,
    global_choice: Option<&str>,
    provider_exists: impl Fn(&str) -> bool,
    consented: bool,
) -> Route {
    let usable = |route: Option<Route>| match route {
        Some(Route::Online(id)) if !provider_exists(&id) => None,
        other => other,
    };
    let route = usable(parse_route(mode_choice))
        .or_else(|| usable(parse_route(global_choice)))
        .unwrap_or(Route::Local);
    match route {
        Route::Online(_) if !consented => Route::Local,
        route => route,
    }
}

// ---------------------------------------------------------------------------
// 音频

/// 上传的音频格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    /// 无损，约为 WAV 的一半大小。
    Flac,
    /// 16 位 PCM，兼容性最好。
    Wav,
}

impl AudioFormat {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "flac" => Some(Self::Flac),
            "wav" => Some(Self::Wav),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flac => "flac",
            Self::Wav => "wav",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Flac => "audio/flac",
            Self::Wav => "audio/wav",
        }
    }

    /// multipart 里的文件名（服务端常按扩展名判断格式）。
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Flac => "audio.flac",
            Self::Wav => "audio.wav",
        }
    }
}

fn to_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

/// 16 kHz 单声道 16 位 PCM 的 WAV。
pub fn encode_wav(samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt 块长度
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // 单声道
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes()); // 每秒字节数
    out.extend_from_slice(&2u16.to_le_bytes()); // 每帧字节数
    out.extend_from_slice(&16u16.to_le_bytes()); // 位深
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&to_i16(s).to_le_bytes());
    }
    out
}

/// 16 kHz 单声道 16 位的 FLAC。
pub fn encode_flac(samples: &[f32]) -> Result<Vec<u8>, String> {
    use flacenc::component::BitRepr;
    use flacenc::error::Verify;

    let pcm: Vec<i32> = samples.iter().map(|&s| to_i16(s) as i32).collect();
    let config = flacenc::config::Encoder::default()
        .into_verified()
        .map_err(|(_, e)| format!("FLAC config: {e:?}"))?;
    let source = flacenc::source::MemSource::from_samples(&pcm, 1, 16, SAMPLE_RATE as usize);
    let stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
        .map_err(|e| format!("FLAC encode: {e:?}"))?;
    let mut sink = flacenc::bitsink::ByteSink::new();
    stream
        .write(&mut sink)
        .map_err(|e| format!("FLAC write: {e:?}"))?;
    Ok(sink.as_slice().to_vec())
}

/// 按要求的格式编码；FLAC 编码失败时退回 WAV（返回实际用的格式）。
pub fn encode(samples: &[f32], format: AudioFormat) -> (Vec<u8>, AudioFormat) {
    match format {
        AudioFormat::Flac => match encode_flac(samples) {
            Ok(bytes) => (bytes, AudioFormat::Flac),
            Err(_) => (encode_wav(samples), AudioFormat::Wav),
        },
        AudioFormat::Wav => (encode_wav(samples), AudioFormat::Wav),
    }
}

/// 均方根低于这个值（约 -60 dBFS）的录音当作没说话。
pub const SILENCE_RMS: f32 = 0.001;

/// 录音是不是几乎没有声音。这样的录音不上传：Whisper 类模型对静音会编出整句话
/// （实测 whisper.cpp + large-v3-turbo 对 1 秒静音返回「请不吝点赞 订阅 转发……」），
/// 而且没必要把它发出去。Handy 开着 VAD 时静音段本来就去掉了，这条主要防 VAD 关着的情况。
pub fn is_silent(samples: &[f32]) -> bool {
    if samples.is_empty() {
        return true;
    }
    let energy: f64 = samples.iter().map(|&s| (s as f64) * (s as f64)).sum();
    ((energy / samples.len() as f64).sqrt() as f32) < SILENCE_RMS
}

// ---------------------------------------------------------------------------
// 请求

/// `base_url` 后面接 `/audio/transcriptions`；已经写了完整地址的不重复加。
pub fn endpoint(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/audio/transcriptions") {
        base.to_string()
    } else {
        format!("{base}/audio/transcriptions")
    }
}

/// 发给服务商的 `language`。服务商设了就用它的，否则跟随 Handy 的识别语言；
/// `auto` 或空不传。只取主标签（`zh-Hans` → `zh`），接口要的是 ISO-639-1。
pub fn language_param(provider_language: Option<&str>, app_language: &str) -> Option<String> {
    let lang = provider_language
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .unwrap_or(app_language)
        .trim();
    if lang.is_empty() || lang.eq_ignore_ascii_case("auto") {
        return None;
    }
    let primary = lang.split(['-', '_']).next().unwrap_or(lang);
    Some(primary.to_ascii_lowercase())
}

/// prompt 最多多少个字符。Whisper 只看最后 224 个 token，中文一个字约 1～2 个 token。
pub const MAX_PROMPT_CHARS: usize = 200;

/// 服务商的提示词，加上（打开时）自定义词表，最多 [`MAX_PROMPT_CHARS`] 个字符。
/// 放不下的词整个丢掉，不截半个词。
pub fn build_prompt(prompt: &str, custom_words: &[String], include_words: bool) -> Option<String> {
    let mut out: String = prompt.trim().chars().take(MAX_PROMPT_CHARS).collect();
    if include_words {
        let mut count = out.chars().count();
        let mut words_added = false;
        for word in custom_words
            .iter()
            .map(|w| w.trim())
            .filter(|w| !w.is_empty())
        {
            // 提示词和词表之间空一格，词和词之间用逗号
            let sep = match (out.is_empty(), words_added) {
                (true, _) => "",
                (false, false) => " ",
                (false, true) => ", ",
            };
            let added = sep.chars().count() + word.chars().count();
            if count + added > MAX_PROMPT_CHARS {
                continue;
            }
            out.push_str(sep);
            out.push_str(word);
            count += added;
            words_added = true;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// 整个请求的超时：设定值 + 录音秒数 / 4（长录音上传和识别都更久），最多 5 分钟。
pub fn timeout(configured_secs: u32, audio_secs: f32) -> Duration {
    let extra = (audio_secs.max(0.0) / 4.0) as f64;
    Duration::from_secs_f64((configured_secs as f64 + extra).min(300.0))
}

/// 一次转写请求的字段（OpenAI `audio/transcriptions`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptionRequest {
    pub model: String,
    pub language: Option<String>,
    pub prompt: Option<String>,
}

impl TranscriptionRequest {
    /// multipart 的文字字段，顺序固定。
    pub fn fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = vec![
            ("model", self.model.trim().to_string()),
            ("response_format", "json".to_string()),
            ("temperature", "0".to_string()),
        ];
        if let Some(language) = &self.language {
            fields.push(("language", language.clone()));
        }
        if let Some(prompt) = &self.prompt {
            fields.push(("prompt", prompt.clone()));
        }
        fields
    }
}

/// 组装好的 multipart/form-data 请求体。
#[derive(Debug, Clone)]
pub struct Multipart {
    pub content_type: String,
    pub body: Vec<u8>,
}

/// 组装 multipart/form-data：文字字段在前，文件字段 `file` 在最后。
/// `boundary` 由调用方给（每次请求换一个即可，测试里固定）。
pub fn multipart(
    boundary: &str,
    fields: &[(&str, String)],
    format: AudioFormat,
    audio: &[u8],
) -> Multipart {
    let mut body = Vec::with_capacity(audio.len() + 512);
    for (name, value) in fields {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n")
                .as_bytes(),
        );
        body.extend_from_slice(value.as_bytes());
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
            format.file_name(),
            format.mime()
        )
        .as_bytes(),
    );
    body.extend_from_slice(audio);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Multipart {
        content_type: format!("multipart/form-data; boundary={boundary}"),
        body,
    }
}

// ---------------------------------------------------------------------------
// 结果

/// 线上识别失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsrError {
    /// 超过时限没有回复。
    Timeout,
    /// 连不上（地址错、服务没开、断网、证书问题）。
    Connect(String),
    /// 服务返回了错误状态码。
    Http { status: u16, message: String },
    /// 返回 2xx 但内容不是预期的格式。
    BadResponse(String),
    /// 配置不全（没有地址或模型名）。
    NotConfigured,
}

impl AsrError {
    /// 历史和界面里用的原因代码（前端按它翻译）。
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::Connect(_) => "connect",
            Self::Http {
                status: 401 | 403, ..
            } => "auth",
            Self::Http { status: 404, .. } => "not_found",
            Self::Http { status: 413, .. } => "too_large",
            Self::Http { status: 429, .. } => "rate_limited",
            Self::Http {
                status: 500..=599, ..
            } => "server",
            Self::Http { .. } => "http",
            Self::BadResponse(_) => "bad_response",
            Self::NotConfigured => "not_configured",
        }
    }
}

impl fmt::Display for AsrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout => write!(f, "timed out"),
            Self::Connect(e) => write!(f, "could not connect: {e}"),
            Self::Http { status, message } if message.is_empty() => write!(f, "HTTP {status}"),
            Self::Http { status, message } => write!(f, "HTTP {status}: {message}"),
            Self::BadResponse(e) => write!(f, "unexpected response: {e}"),
            Self::NotConfigured => write!(f, "the service address or model is missing"),
        }
    }
}

impl std::error::Error for AsrError {}

/// 错误信息最多留多少个字符（会显示在提示里、写进日志）。
const MAX_MESSAGE_CHARS: usize = 200;

fn short(text: &str) -> String {
    let text = text.trim();
    let mut out: String = text.chars().take(MAX_MESSAGE_CHARS).collect();
    if text.chars().count() > MAX_MESSAGE_CHARS {
        out.push('…');
    }
    out
}

/// 错误正文里的说明：OpenAI 的 `{"error":{"message":…}}`、whisper.cpp 的 `{"error":"…"}`、
/// 其他的 `{"message"|"detail":…}`，都不是就取正文开头。
fn error_message(body: &str) -> String {
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(body) {
        let found = json
            .pointer("/error/message")
            .or_else(|| json.get("error"))
            .or_else(|| json.get("message"))
            .or_else(|| json.get("detail"))
            .and_then(|v| v.as_str());
        if let Some(message) = found {
            return short(message);
        }
    }
    short(body)
}

/// 一次线上识别的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    /// 识别文本。
    pub text: String,
    /// 服务顺带给的整理稿：去掉了口头禅和重复、理顺了句子（只有 [`crate::gateway`] 有）。
    pub polished: Option<String>,
}

impl From<String> for Transcript {
    fn from(text: String) -> Self {
        Self {
            text,
            polished: None,
        }
    }
}

/// 2xx 的正文解析成 JSON；别的状态码变成带服务说明的错误。
pub(crate) fn json_body(status: u16, body: &str) -> Result<serde_json::Value, AsrError> {
    if !(200..300).contains(&status) {
        return Err(AsrError::Http {
            status,
            message: error_message(body),
        });
    }
    serde_json::from_str(body.trim())
        .map_err(|_| AsrError::BadResponse(format!("not JSON: {}", short(body))))
}

/// 把返回的状态码和正文变成识别文本。
///
/// 2xx 要求正文是 JSON 且有字符串字段 `text`（可以是空串：没听到说话）。
pub fn parse_response(status: u16, body: &str) -> Result<String, AsrError> {
    let json = json_body(status, body)?;
    match json.get("text") {
        Some(serde_json::Value::String(text)) => Ok(text.trim().to_string()),
        _ => Err(AsrError::BadResponse(format!(
            "no \"text\" field: {}",
            short(body)
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_round_trip_and_bad_values_follow() {
        assert_eq!(parse_route(Some("local")), Some(Route::Local));
        assert_eq!(
            parse_route(Some("online:groq")),
            Some(Route::Online("groq".into()))
        );
        assert_eq!(Route::Online("x".into()).to_setting(), "online:x");
        for bad in [
            None,
            Some(""),
            Some("online:"),
            Some("cloud"),
            Some("qwen3"),
        ] {
            assert_eq!(parse_route(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn resolve_prefers_mode_then_global_then_local() {
        let exists = |id: &str| id == "a" || id == "b";
        assert_eq!(resolve(None, None, exists, true), Route::Local);
        assert_eq!(
            resolve(None, Some("online:a"), exists, true),
            Route::Online("a".into())
        );
        assert_eq!(
            resolve(Some("online:b"), Some("online:a"), exists, true),
            Route::Online("b".into())
        );
        assert_eq!(
            resolve(Some("local"), Some("online:a"), exists, true),
            Route::Local
        );
        // 模式引用的服务商删了：跟随全局
        assert_eq!(
            resolve(Some("online:gone"), Some("online:a"), exists, true),
            Route::Online("a".into())
        );
        // 全局的也删了：本地
        assert_eq!(
            resolve(Some("online:gone"), Some("online:gone2"), exists, true),
            Route::Local
        );
    }

    #[test]
    fn online_needs_consent() {
        let exists = |_: &str| true;
        assert_eq!(resolve(Some("online:a"), None, exists, false), Route::Local);
        assert_eq!(resolve(None, Some("online:a"), exists, false), Route::Local);
    }

    fn tone(secs: f32) -> Vec<f32> {
        (0..(secs * SAMPLE_RATE as f32) as usize)
            .map(|i| 0.3 * (i as f32 * 440.0 * std::f32::consts::TAU / SAMPLE_RATE as f32).sin())
            .collect()
    }

    #[test]
    fn wav_header_is_16k_mono_16bit() {
        let wav = encode_wav(&[0.0, 1.0, -1.0, 2.0]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(u16::from_le_bytes(wav[22..24].try_into().unwrap()), 1);
        assert_eq!(u16::from_le_bytes(wav[34..36].try_into().unwrap()), 16);
        assert_eq!(u32::from_le_bytes(wav[40..44].try_into().unwrap()), 8);
        assert_eq!(wav.len(), 44 + 8);
        // 超出范围的采样被截到最大值
        assert_eq!(
            i16::from_le_bytes(wav[46..48].try_into().unwrap()),
            i16::MAX
        );
        assert_eq!(
            i16::from_le_bytes(wav[50..52].try_into().unwrap()),
            i16::MAX
        );
    }

    #[test]
    fn flac_is_valid_and_smaller_than_wav() {
        let samples = tone(2.0);
        let flac = encode_flac(&samples).unwrap();
        assert_eq!(&flac[0..4], b"fLaC");
        assert!(
            flac.len() < encode_wav(&samples).len() / 2,
            "{}",
            flac.len()
        );
        let (_, used) = encode(&samples, AudioFormat::Flac);
        assert_eq!(used, AudioFormat::Flac);
        // 很短的音频（不到一个块）也能编码
        assert!(encode_flac(&tone(0.01)).is_ok());
    }

    #[test]
    fn silence_is_detected_but_quiet_speech_is_not() {
        assert!(is_silent(&[]));
        assert!(is_silent(&vec![0.0; 16_000]));
        assert!(is_silent(&vec![0.0005; 16_000]));
        // 很轻的说话（约 -40 dBFS）不算静音
        let quiet: Vec<f32> = tone(1.0).iter().map(|s| s / 30.0).collect();
        assert!(!is_silent(&quiet));
        assert!(!is_silent(&tone(1.0)));
    }

    #[test]
    fn endpoint_is_appended_once() {
        assert_eq!(
            endpoint("https://api.groq.com/openai/v1/"),
            "https://api.groq.com/openai/v1/audio/transcriptions"
        );
        assert_eq!(
            endpoint("http://127.0.0.1:8080/v1/audio/transcriptions"),
            "http://127.0.0.1:8080/v1/audio/transcriptions"
        );
    }

    #[test]
    fn language_follows_the_app_unless_set() {
        assert_eq!(language_param(None, "zh"), Some("zh".into()));
        assert_eq!(language_param(Some(""), "zh-Hans"), Some("zh".into()));
        assert_eq!(language_param(Some("en"), "zh"), Some("en".into()));
        assert_eq!(language_param(None, "auto"), None);
        assert_eq!(language_param(Some("auto"), "zh"), None);
        assert_eq!(language_param(None, ""), None);
    }

    #[test]
    fn prompt_joins_words_within_the_limit() {
        let words: Vec<String> = ["Tauri", "SPEXT", " "].map(String::from).to_vec();
        assert_eq!(build_prompt("", &words, false), None);
        assert_eq!(build_prompt("", &words, true), Some("Tauri, SPEXT".into()));
        assert_eq!(
            build_prompt("简体中文。", &words, true),
            Some("简体中文。 Tauri, SPEXT".into())
        );
        assert_eq!(build_prompt("你好", &words, false), Some("你好".into()));
        let many: Vec<String> = (0..100).map(|i| format!("word{i}")).collect();
        let prompt = build_prompt("", &many, true).unwrap();
        assert!(prompt.chars().count() <= MAX_PROMPT_CHARS);
        assert!(prompt.ends_with(|c: char| c.is_ascii_digit()));
        let long = "长".repeat(300);
        assert_eq!(
            build_prompt(&long, &words, true).unwrap().chars().count(),
            MAX_PROMPT_CHARS
        );
    }

    #[test]
    fn timeout_grows_with_audio() {
        assert_eq!(timeout(10, 0.0), Duration::from_secs(10));
        assert_eq!(timeout(10, 40.0), Duration::from_secs(20));
        assert_eq!(timeout(10, 10_000.0), Duration::from_secs(300));
    }

    #[test]
    fn multipart_body_has_fields_then_file() {
        let req = TranscriptionRequest {
            model: " whisper-1 ".into(),
            language: Some("zh".into()),
            prompt: None,
        };
        let m = multipart("XX", &req.fields(), AudioFormat::Wav, b"RIFFdata");
        assert_eq!(m.content_type, "multipart/form-data; boundary=XX");
        let body = String::from_utf8(m.body).unwrap();
        assert!(body.starts_with(
            "--XX\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\nwhisper-1\r\n"
        ));
        assert!(body.contains("name=\"response_format\"\r\n\r\njson\r\n"));
        assert!(body.contains("name=\"language\"\r\n\r\nzh\r\n"));
        assert!(!body.contains("name=\"prompt\""));
        assert!(body.ends_with(
            "name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav\r\n\r\nRIFFdata\r\n--XX--\r\n"
        ));
    }

    #[test]
    fn responses_are_parsed() {
        assert_eq!(
            parse_response(200, r#"{"text":" 你好 hello "}"#),
            Ok("你好 hello".into())
        );
        assert_eq!(parse_response(200, "{\"text\":\"\"}\n"), Ok(String::new()));
        assert!(matches!(
            parse_response(200, "hello"),
            Err(AsrError::BadResponse(_))
        ));
        assert!(matches!(
            parse_response(200, r#"{"result":"x"}"#),
            Err(AsrError::BadResponse(_))
        ));
        assert!(matches!(
            parse_response(200, r#"{"text":null}"#),
            Err(AsrError::BadResponse(_))
        ));
    }

    #[test]
    fn errors_keep_the_service_message() {
        let e = parse_response(401, r#"{"error":{"message":"Invalid API Key","type":"x"}}"#)
            .unwrap_err();
        assert_eq!(e.reason(), "auth");
        assert_eq!(e.to_string(), "HTTP 401: Invalid API Key");
        let e = parse_response(500, r#"{"error":"failed to read audio"}"#).unwrap_err();
        assert_eq!(e.reason(), "server");
        assert_eq!(e.to_string(), "HTTP 500: failed to read audio");
        let e = parse_response(429, "slow down").unwrap_err();
        assert_eq!(e.reason(), "rate_limited");
        assert_eq!(parse_response(404, "").unwrap_err().reason(), "not_found");
        assert_eq!(parse_response(413, "").unwrap_err().reason(), "too_large");
        assert_eq!(parse_response(400, "").unwrap_err().reason(), "http");
        let long = "x".repeat(1000);
        let e = parse_response(502, &long).unwrap_err();
        assert!(e.to_string().chars().count() < 260);
        assert_eq!(AsrError::Timeout.reason(), "timeout");
        assert_eq!(AsrError::Connect("refused".into()).reason(), "connect");
    }
}
