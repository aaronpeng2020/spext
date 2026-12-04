//! 同步密钥：32 字节随机数，文本形式和配对链接，派生出空间 id、访问凭证、加密密钥、记录 id 的 HMAC 密钥。
//! 格式见 docs/sync-protocol.md「密钥」。

use hkdf::Hkdf;
use sha2::{Digest, Sha256};

/// 同步密钥文本的前缀（含格式版本）。
pub const CODE_PREFIX: &str = "SPEXT1";
/// 格式版本（同时写在编码的第一个字节里）。
pub const CODE_VERSION: u8 = 1;
/// 配对链接的开头。
pub const LINK_PREFIX: &str = "spext://sync/join?";

const HKDF_SALT: &[u8] = b"spext-sync/v1";
const CHECK_TAG: &[u8] = b"spext-sync/v1/code";

/// Crockford Base32 的字母表（没有 I、L、O、U）。
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyError {
    /// 不是 `SPEXT1-` 开头
    Prefix,
    /// 有不认识的字符
    Character(char),
    /// 长度不对
    Length,
    /// 版本号不认识（以后的格式）
    Version(u8),
    /// 校验不对：抄错了
    Checksum,
    /// 配对链接缺少服务端地址或密钥、缺版本号、参数重复、百分号编码不对
    Link,
    /// 服务端地址不安全或不合法（不是 https://，见 [`crate::transport::check_server`]）
    Server(String),
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyError::Prefix => write!(f, "sync key must start with {CODE_PREFIX}-"),
            KeyError::Character(c) => write!(f, "unexpected character {c:?} in sync key"),
            KeyError::Length => write!(f, "sync key has the wrong length"),
            KeyError::Version(v) => write!(f, "sync key version {v} is not supported"),
            KeyError::Checksum => write!(f, "sync key checksum mismatch (typo?)"),
            KeyError::Link => write!(
                f,
                "pairing link is malformed or missing the server or the key"
            ),
            KeyError::Server(e) => {
                write!(f, "pairing link has an unacceptable server address: {e}")
            }
        }
    }
}

impl std::error::Error for KeyError {}

/// 同步密钥。`Debug` 不打印内容。
#[derive(Clone, PartialEq, Eq)]
pub struct SyncKey([u8; 32]);

impl std::fmt::Debug for SyncKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SyncKey(..)")
    }
}

/// 从同步密钥派生的值。
#[derive(Clone)]
pub struct Derived {
    /// 同步空间 id（16 字节，32 位小写十六进制给服务端）
    pub space: [u8; 16],
    /// 访问凭证（Bearer，base64url 无填充）
    pub auth: [u8; 32],
    /// 记录加密密钥（XChaCha20-Poly1305）
    pub enc: [u8; 32],
    /// 记录 id 的 HMAC-SHA256 密钥
    pub rid: [u8; 32],
}

impl std::fmt::Debug for Derived {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Derived {{ space: {} }}", hex(&self.space))
    }
}

impl Derived {
    pub fn space_hex(&self) -> String {
        hex(&self.space)
    }

    /// `Authorization: Bearer <这个>`
    pub fn auth_token(&self) -> String {
        use base64::Engine;
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(self.auth)
    }
}

impl SyncKey {
    pub fn from_bytes(b: [u8; 32]) -> Self {
        Self(b)
    }

    pub fn generate() -> Self {
        let mut b = [0u8; 32];
        getrandom::getrandom(&mut b).expect("system random number generator");
        Self(b)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn derive(&self) -> Derived {
        let hk = Hkdf::<Sha256>::new(Some(HKDF_SALT), &self.0);
        let mut space = [0u8; 16];
        let mut auth = [0u8; 32];
        let mut enc = [0u8; 32];
        let mut rid = [0u8; 32];
        // 长度都在 HKDF 的上限（255 × 32）之内，不会失败
        hk.expand(b"space-id", &mut space).expect("hkdf length");
        hk.expand(b"auth", &mut auth).expect("hkdf length");
        hk.expand(b"enc", &mut enc).expect("hkdf length");
        hk.expand(b"rid", &mut rid).expect("hkdf length");
        Derived {
            space,
            auth,
            enc,
            rid,
        }
    }

    fn checksum(&self) -> [u8; 4] {
        let mut h = Sha256::new();
        h.update(CHECK_TAG);
        h.update([CODE_VERSION]);
        h.update(self.0);
        let d = h.finalize();
        [d[0], d[1], d[2], d[3]]
    }

    /// 文本形式：`SPEXT1-` + 版本、密钥、校验共 37 字节的 Crockford Base32（60 个字符），每 5 个字符一组用 `-` 隔开。
    pub fn to_code(&self) -> String {
        let mut raw = Vec::with_capacity(37);
        raw.push(CODE_VERSION);
        raw.extend_from_slice(&self.0);
        raw.extend_from_slice(&self.checksum());
        let b32 = base32_encode(&raw);
        let groups: Vec<&str> = b32
            .as_bytes()
            .chunks(5)
            .map(|c| std::str::from_utf8(c).expect("ascii"))
            .collect();
        format!("{CODE_PREFIX}-{}", groups.join("-"))
    }

    /// 解析文本形式。大小写、空白、`-` 都不计较；O 当 0，I / L 当 1。
    pub fn from_code(code: &str) -> Result<Self, KeyError> {
        let cleaned: String = code
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>()
            .to_ascii_uppercase();
        let body = cleaned.strip_prefix(CODE_PREFIX).ok_or(KeyError::Prefix)?;
        let raw = base32_decode(body)?;
        if raw.len() != 37 {
            return Err(KeyError::Length);
        }
        if raw[0] != CODE_VERSION {
            return Err(KeyError::Version(raw[0]));
        }
        let mut k = [0u8; 32];
        k.copy_from_slice(&raw[1..33]);
        let key = SyncKey(k);
        if key.checksum()[..] != raw[33..37] {
            return Err(KeyError::Checksum);
        }
        Ok(key)
    }
}

/// 配对信息：服务端地址 + 同步密钥。二维码和「粘贴一行」都用 [`Pairing::to_link`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pairing {
    pub server: String,
    pub key: SyncKey,
}

impl Pairing {
    pub fn to_link(&self) -> String {
        format!(
            "{LINK_PREFIX}v={CODE_VERSION}&s={}&k={}",
            percent_encode(&self.server),
            self.key.to_code()
        )
    }

    /// 解析配对链接（协议 §2.2）。只有密钥（没有服务端地址）时用 `default_server`。
    /// 服务端地址只收 `https://`（回环地址例外）；要收局域网的 `http://` 用 [`Pairing::parse_with`]。
    ///
    /// 解析成功不等于可以加入：扫到的链接可能是别人给的（装着别人的密钥和服务器），
    /// 加入前要用 [`crate::Engine::preview_join`] 给用户看清楚、确认后再 [`crate::Engine::join`]。
    pub fn parse(text: &str, default_server: Option<&str>) -> Result<Self, KeyError> {
        Self::parse_with(text, default_server, false)
    }

    /// 同 [`Pairing::parse`]，`allow_insecure_http` 为真时也收非回环地址的 `http://`（用户明确打开的「不安全」开关）。
    pub fn parse_with(
        text: &str,
        default_server: Option<&str>,
        allow_insecure_http: bool,
    ) -> Result<Self, KeyError> {
        let text = text.trim();
        let check = |server: &str| {
            crate::transport::check_server(server, allow_insecure_http)
                .map(|_| ())
                .map_err(KeyError::Server)
        };
        let Some(query) = text.strip_prefix(LINK_PREFIX) else {
            let key = SyncKey::from_code(text)?;
            let server = default_server.ok_or(KeyError::Link)?.to_string();
            check(&server)?;
            return Ok(Pairing { server, key });
        };
        let mut version = None;
        let mut server = None;
        let mut key = None;
        for part in query.split('&') {
            let (k, v) = part.split_once('=').unwrap_or((part, ""));
            let slot_taken = match k {
                "v" => version.replace(v).is_some(),
                "s" => server
                    .replace(percent_decode(v).ok_or(KeyError::Link)?)
                    .is_some(),
                "k" => key.replace(v).is_some(),
                // 不认识的参数（以后加的）忽略
                _ => false,
            };
            if slot_taken {
                // 重复的参数：哪一个算数各家实现可能不一样，一律拒绝
                return Err(KeyError::Link);
            }
        }
        let v = version.ok_or(KeyError::Link)?;
        if v.is_empty() || v.len() > 3 || !v.bytes().all(|b| b.is_ascii_digit()) {
            return Err(KeyError::Link);
        }
        let v: u8 = v.parse().map_err(|_| KeyError::Link)?;
        if v != CODE_VERSION {
            return Err(KeyError::Version(v));
        }
        let (Some(server), Some(key)) = (server, key) else {
            return Err(KeyError::Link);
        };
        check(&server)?;
        Ok(Pairing {
            server,
            key: SyncKey::from_code(key)?,
        })
    }
}

pub fn hex(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push_str(&format!("{x:02x}"));
    }
    s
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
        .collect()
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buf: u32 = 0;
    let mut bits = 0;
    for &b in data {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn base32_value(c: char) -> Option<u32> {
    let c = match c {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    };
    ALPHABET
        .iter()
        .position(|&a| a as char == c)
        .map(|p| p as u32)
}

fn base32_decode(s: &str) -> Result<Vec<u8>, KeyError> {
    let mut out = Vec::new();
    let mut buf: u32 = 0;
    let mut bits = 0;
    for c in s.chars() {
        let v = base32_value(c).ok_or(KeyError::Character(c))?;
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            // 严格的两位十六进制（`from_str_radix` 会收 `+1` 这种写法）
            let h = bytes.get(i + 1..i + 3)?;
            if !h.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_key() -> SyncKey {
        let mut b = [0u8; 32];
        for (i, x) in b.iter_mut().enumerate() {
            *x = i as u8;
        }
        SyncKey(b)
    }

    #[test]
    fn hkdf_rfc5869_case_1() {
        // RFC 5869 附录 A.1
        let ikm = [0x0bu8; 22];
        let salt: Vec<u8> = (0x00..=0x0c).collect();
        let info: Vec<u8> = (0xf0..=0xf9).collect();
        let hk = Hkdf::<Sha256>::new(Some(&salt), &ikm);
        let mut okm = [0u8; 42];
        hk.expand(&info, &mut okm).unwrap();
        assert_eq!(
            hex(&okm),
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865"
        );
    }

    #[test]
    fn code_round_trips_and_is_qr_alphanumeric() {
        for _ in 0..50 {
            let k = SyncKey::generate();
            let code = k.to_code();
            assert!(code
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-'));
            assert_eq!(SyncKey::from_code(&code).unwrap(), k);
            assert_eq!(SyncKey::from_code(&code.to_lowercase()).unwrap(), k);
            let spaced = code.replace('-', " ");
            assert_eq!(SyncKey::from_code(&spaced).unwrap(), k);
        }
    }

    #[test]
    fn code_known_answer() {
        let k = test_key();
        assert_eq!(k.to_code(), KAT_CODE);
        let d = k.derive();
        assert_eq!(d.space_hex(), KAT_SPACE);
        assert_eq!(d.auth_token(), KAT_AUTH);
        assert_eq!(hex(&d.enc), KAT_ENC);
        assert_eq!(hex(&d.rid), KAT_RID_KEY);
    }

    pub(crate) const KAT_CODE: &str =
        "SPEXT1-04002-0G30G-2GC1R-81450-P30D1-R7H04-8J2CA-1A5GQ-30CHM-6RW3M-F1YVN-RKJDG";
    pub(crate) const KAT_SPACE: &str = "fe6f559e43b05b22ea832d741d70487d";
    pub(crate) const KAT_AUTH: &str = "wTMSU3yCJOHWJCGZ6U3Zk5onIutcEEPwixOFsLJ1iIg";
    pub(crate) const KAT_ENC: &str =
        "5b268a87dd365c062d7b6195c0ee2f6ff498837f281dac80fa61fd95d96428d9";
    pub(crate) const KAT_RID_KEY: &str =
        "c0b12f6b89b5ddb1ea2dd6f32749d3faaec84709829a2efa157f6b26049e557d";

    #[test]
    fn typos_are_caught() {
        let code = test_key().to_code();
        // 改一个字符
        let mut chars: Vec<char> = code.chars().collect();
        let i = 20;
        chars[i] = if chars[i] == 'A' { 'B' } else { 'A' };
        let bad: String = chars.into_iter().collect();
        assert_eq!(SyncKey::from_code(&bad), Err(KeyError::Checksum));
        // 少一组
        let short = &code[..code.len() - 6];
        assert!(SyncKey::from_code(short).is_err());
        assert_eq!(SyncKey::from_code("hello"), Err(KeyError::Prefix));
        assert_eq!(
            SyncKey::from_code("SPEXT1-UUUU"),
            Err(KeyError::Character('U'))
        );
    }

    #[test]
    fn confusable_letters_are_accepted() {
        let code = test_key().to_code();
        let body = &code[CODE_PREFIX.len()..];
        let fuzzy = format!(
            "{CODE_PREFIX}{}",
            body.replacen('0', "O", 3).replacen('1', "l", 2)
        );
        assert_eq!(SyncKey::from_code(&fuzzy).unwrap(), test_key());
    }

    #[test]
    fn pairing_link_round_trips() {
        let p = Pairing {
            server: "https://sync.example.com:8443/spext".into(),
            key: SyncKey::generate(),
        };
        let link = p.to_link();
        assert!(link.starts_with(LINK_PREFIX));
        assert_eq!(Pairing::parse(&link, None).unwrap(), p);
        // 只有密钥
        let only = Pairing::parse(&p.key.to_code(), Some("http://127.0.0.1:1")).unwrap();
        assert_eq!(only.server, "http://127.0.0.1:1");
        assert_eq!(Pairing::parse(&p.key.to_code(), None), Err(KeyError::Link));
        assert_eq!(
            Pairing::parse("spext://sync/join?v=2&s=a&k=b", None),
            Err(KeyError::Version(2))
        );
    }

    #[test]
    fn pairing_link_rejects_insecure_or_malformed_servers() {
        let code = test_key().to_code();
        let link = |s: &str| format!("{LINK_PREFIX}v=1&s={}&k={code}", percent_encode(s));
        for bad in [
            "http://evil.example.com",
            "http://192.168.1.5:8787",
            "ftp://evil.example.com",
            "https://user@evil.example.com",
            "https://sync.example.com?x=1",
            "",
        ] {
            assert!(
                matches!(Pairing::parse(&link(bad), None), Err(KeyError::Server(_))),
                "{bad}"
            );
        }
        // 局域网自部署：显式打开「不安全」开关才收
        assert!(Pairing::parse_with(&link("http://192.168.1.5:8787"), None, true).is_ok());
        assert!(Pairing::parse(&link("http://127.0.0.1:8787"), None).is_ok());
        // 只有同步码时，默认服务器也要过同样的检查
        assert!(matches!(
            Pairing::parse(&code, Some("http://evil.example.com")),
            Err(KeyError::Server(_))
        ));
    }

    #[test]
    fn pairing_link_needs_one_version_and_no_duplicates() {
        let code = test_key().to_code();
        let s = "https%3A%2F%2Fsync.example.com";
        let ok = format!("{LINK_PREFIX}v=1&s={s}&k={code}");
        assert!(Pairing::parse(&ok, None).is_ok());
        // 不认识的参数忽略
        assert!(Pairing::parse(&format!("{ok}&future=1"), None).is_ok());
        for bad in [
            format!("{LINK_PREFIX}s={s}&k={code}"),
            format!("{LINK_PREFIX}v=&s={s}&k={code}"),
            format!("{LINK_PREFIX}v=%31&s={s}&k={code}"),
            format!("{LINK_PREFIX}v=+1&s={s}&k={code}"),
            format!("{LINK_PREFIX}v=1&v=1&s={s}&k={code}"),
            format!("{LINK_PREFIX}v=1&s={s}&s=https%3A%2F%2Fevil.example.com&k={code}"),
            format!("{LINK_PREFIX}v=1&s={s}&k={code}&k={code}"),
            format!("{LINK_PREFIX}v=1&s=https%3A%2F%2Fsync.example.com%2&k={code}"),
            format!("{LINK_PREFIX}v=1&s=https%3A%2F%2Fsync.example.com%+1&k={code}"),
            format!("{LINK_PREFIX}v=1&s=https%3A%2F%2Fsync.example.com%zz&k={code}"),
            format!("{LINK_PREFIX}v=1&s={s}"),
        ] {
            assert!(Pairing::parse(&bad, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn derived_values_are_independent() {
        let d = test_key().derive();
        assert_ne!(d.auth, d.enc);
        assert_ne!(d.enc, d.rid);
        assert_ne!(&d.auth[..16], &d.space[..]);
    }
}
