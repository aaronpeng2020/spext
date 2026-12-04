//! 记录的加密：XChaCha20-Poly1305，每条记录随机 nonce，关联数据绑空间、记录 id、版本、设备、删除标记。
//! 格式见 docs/sync-protocol.md「加密」。

use crate::key::{hex, Derived};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;

/// 密文格式版本（密文的第一个字节）。
pub const BLOB_VERSION: u8 = 1;
/// 明文补齐到这个长度的整数倍。
pub const PAD_BLOCK: usize = 64;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;

const AAD_RECORD: &[u8] = b"spext-sync/v1/record";
const AAD_DEVICE: &[u8] = b"spext-sync/v1/device";
const RID_TAG: &[u8] = b"spext-sync/v1/rid";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CryptoError {
    /// 格式不对（太短、补齐不对）
    Format,
    /// 密文格式版本不认识（以后的版本写的）：不是坏数据，留着等升级（协议 §3.3）
    UnknownVersion(u8),
    /// 解不开：密钥错、密文或元数据被改过、调包
    Auth,
    /// 解开了但内容不对（JSON 坏了、记录 id 和内容对不上）
    Content,
}

impl std::fmt::Display for CryptoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CryptoError::Format => write!(f, "malformed ciphertext"),
            CryptoError::UnknownVersion(v) => write!(f, "ciphertext format {v} is not supported"),
            CryptoError::Auth => write!(f, "ciphertext failed authentication"),
            CryptoError::Content => write!(f, "decrypted record is inconsistent"),
        }
    }
}

impl std::error::Error for CryptoError {}

/// 一条记录的明文：集合、主键、内容（删除标记没有内容）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plain {
    /// 集合名（`entry`、`term`……）
    pub c: String,
    /// 集合里的主键
    pub k: String,
    /// 内容；删除标记为 `null`
    #[serde(default)]
    pub d: Option<serde_json::Value>,
}

/// 服务端看得到、但被关联数据绑住的元数据。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Meta<'a> {
    pub rid: &'a [u8; 16],
    pub ver: u64,
    pub device: &'a [u8; 16],
    pub deleted: bool,
}

/// 记录 id：HMAC-SHA256(rid 密钥, 标签 0 集合 0 主键) 的前 16 字节。
pub fn rid(keys: &Derived, coll: &str, key: &str) -> [u8; 16] {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(&keys.rid).expect("hmac key length");
    mac.update(RID_TAG);
    mac.update(&[0]);
    mac.update(coll.as_bytes());
    mac.update(&[0]);
    mac.update(key.as_bytes());
    let out = mac.finalize().into_bytes();
    let mut r = [0u8; 16];
    r.copy_from_slice(&out[..16]);
    r
}

pub fn rid_hex(keys: &Derived, coll: &str, key: &str) -> String {
    hex(&rid(keys, coll, key))
}

fn record_aad(keys: &Derived, m: &Meta) -> Vec<u8> {
    let mut a = Vec::with_capacity(AAD_RECORD.len() + 1 + 16 + 16 + 8 + 16 + 1);
    a.extend_from_slice(AAD_RECORD);
    a.push(0);
    a.extend_from_slice(&keys.space);
    a.extend_from_slice(m.rid);
    a.extend_from_slice(&m.ver.to_be_bytes());
    a.extend_from_slice(m.device);
    a.push(m.deleted as u8);
    a
}

fn device_aad(keys: &Derived, device: &[u8; 16]) -> Vec<u8> {
    let mut a = Vec::with_capacity(AAD_DEVICE.len() + 1 + 32);
    a.extend_from_slice(AAD_DEVICE);
    a.push(0);
    a.extend_from_slice(&keys.space);
    a.extend_from_slice(device);
    a
}

/// 补齐：4 字节大端长度 + 内容 + 0，总长是 [`PAD_BLOCK`] 的整数倍。
fn pad(body: &[u8]) -> Vec<u8> {
    let len = 4 + body.len();
    let total = len.div_ceil(PAD_BLOCK) * PAD_BLOCK;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    out.resize(total, 0);
    out
}

fn unpad(p: &[u8]) -> Result<&[u8], CryptoError> {
    if p.len() < 4 || !p.len().is_multiple_of(PAD_BLOCK) {
        return Err(CryptoError::Format);
    }
    let n = u32::from_be_bytes([p[0], p[1], p[2], p[3]]) as usize;
    let body = p.get(4..4 + n).ok_or(CryptoError::Format)?;
    if p[4 + n..].iter().any(|&b| b != 0) {
        return Err(CryptoError::Format);
    }
    Ok(body)
}

fn random_nonce() -> [u8; NONCE_LEN] {
    let mut n = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut n).expect("system random number generator");
    n
}

fn seal_raw(key: &[u8; 32], nonce: &[u8; NONCE_LEN], aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let cipher = XChaCha20Poly1305::new(key.into());
    let ct = cipher
        .encrypt(XNonce::from_slice(nonce), Payload { msg: plain, aad })
        .expect("encryption does not fail for in-memory buffers");
    let mut out = Vec::with_capacity(1 + NONCE_LEN + ct.len());
    out.push(BLOB_VERSION);
    out.extend_from_slice(nonce);
    out.extend_from_slice(&ct);
    out
}

fn open_raw(key: &[u8; 32], aad: &[u8], blob: &[u8]) -> Result<Vec<u8>, CryptoError> {
    match blob.first() {
        None => return Err(CryptoError::Format),
        Some(&v) if v != BLOB_VERSION => return Err(CryptoError::UnknownVersion(v)),
        _ => {}
    }
    if blob.len() < 1 + NONCE_LEN + TAG_LEN {
        return Err(CryptoError::Format);
    }
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(
            XNonce::from_slice(&blob[1..1 + NONCE_LEN]),
            Payload {
                msg: &blob[1 + NONCE_LEN..],
                aad,
            },
        )
        .map_err(|_| CryptoError::Auth)
}

/// 加密一条记录（nonce 随机）。
pub fn seal(keys: &Derived, meta: &Meta, plain: &Plain) -> Vec<u8> {
    seal_with_nonce(keys, meta, plain, &random_nonce())
}

/// 固定 nonce 的加密，只给已知答案测试用。
pub fn seal_with_nonce(keys: &Derived, meta: &Meta, plain: &Plain, nonce: &[u8; 24]) -> Vec<u8> {
    let body = serde_json::to_vec(plain).expect("serializing a record");
    seal_raw(&keys.enc, nonce, &record_aad(keys, meta), &pad(&body))
}

/// 解密并检查：关联数据对得上、明文里的集合和主键算出来的记录 id 就是 `meta.rid`、删除标记和内容一致。
pub fn open(keys: &Derived, meta: &Meta, blob: &[u8]) -> Result<Plain, CryptoError> {
    let padded = open_raw(&keys.enc, &record_aad(keys, meta), blob)?;
    let body = unpad(&padded)?;
    let plain: Plain = serde_json::from_slice(body).map_err(|_| CryptoError::Content)?;
    if &rid(keys, &plain.c, &plain.k) != meta.rid || plain.d.is_none() != meta.deleted {
        return Err(CryptoError::Content);
    }
    Ok(plain)
}

/// 设备信息（名字、平台），服务端只看到密文。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DeviceInfo {
    pub name: String,
    #[serde(default)]
    pub platform: String,
}

pub fn seal_device(keys: &Derived, device: &[u8; 16], info: &DeviceInfo) -> Vec<u8> {
    let body = serde_json::to_vec(info).expect("serializing device info");
    seal_raw(
        &keys.enc,
        &random_nonce(),
        &device_aad(keys, device),
        &pad(&body),
    )
}

pub fn open_device(
    keys: &Derived,
    device: &[u8; 16],
    blob: &[u8],
) -> Result<DeviceInfo, CryptoError> {
    let padded = open_raw(&keys.enc, &device_aad(keys, device), blob)?;
    serde_json::from_slice(unpad(&padded)?).map_err(|_| CryptoError::Content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key::{unhex, SyncKey};

    fn keys() -> Derived {
        let mut b = [0u8; 32];
        for (i, x) in b.iter_mut().enumerate() {
            *x = i as u8;
        }
        SyncKey::from_bytes(b).derive()
    }

    #[test]
    fn xchacha20poly1305_draft_vector() {
        // draft-irtf-cfrg-xchacha-03 附录 A.3.1
        let key: Vec<u8> = (0x80..=0x9f).collect();
        let nonce: Vec<u8> = (0x40..=0x57).collect();
        let aad = unhex("50515253c0c1c2c3c4c5c6c7").unwrap();
        let pt = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";
        let cipher = XChaCha20Poly1305::new_from_slice(&key).unwrap();
        let out = cipher
            .encrypt(XNonce::from_slice(&nonce), Payload { msg: pt, aad: &aad })
            .unwrap();
        let expected_ct = "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6708c54c216cb96b72e1213b4522f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff921f9664c97637da9768812f615c68b13b52e";
        let expected_tag = "c0875924c1c7987947deafd8780acf49";
        assert_eq!(hex(&out), format!("{expected_ct}{expected_tag}"));
    }

    fn sample() -> (Plain, [u8; 16], [u8; 16]) {
        let k = keys();
        let plain = Plain {
            c: "term".into(),
            k: "会话".into(),
            d: Some(serde_json::json!({"term": "会话", "weight": 1.0})),
        };
        let r = rid(&k, &plain.c, &plain.k);
        (plain, r, [7u8; 16])
    }

    #[test]
    fn record_known_answer() {
        let k = keys();
        let (plain, r, dev) = sample();
        let meta = Meta {
            rid: &r,
            ver: 0x0001_0000_0000_0001,
            device: &dev,
            deleted: false,
        };
        assert_eq!(hex(&r), KAT_RID);
        let blob = seal_with_nonce(&k, &meta, &plain, &[9u8; 24]);
        assert_eq!(hex(&blob), KAT_BLOB);
        assert_eq!(open(&k, &meta, &blob).unwrap(), plain);
    }

    const KAT_RID: &str = "49c20580dbf5d7ab29d8f588adbb2efb";
    const KAT_BLOB: &str = "01090909090909090909090909090909090909090909090909ceef3fc7e2da44cdf939172a387c36fb505d1cd1899b42967610e22694ad528c680a7c8bc40a99025a32d66dc4e1e1121d6d12a9fedd4167f1174bc0189f0f331985170e7e15e67ea526b81980bce281";

    #[test]
    fn tampering_is_rejected() {
        let k = keys();
        let (plain, r, dev) = sample();
        let meta = Meta {
            rid: &r,
            ver: 42,
            device: &dev,
            deleted: false,
        };
        let blob = seal(&k, &meta, &plain);
        assert_eq!(open(&k, &meta, &blob).unwrap(), plain);
        // 改密文的任何一个字节
        for i in [1, 10, 30, blob.len() - 1] {
            let mut b = blob.clone();
            b[i] ^= 1;
            assert_eq!(open(&k, &meta, &b), Err(CryptoError::Auth), "byte {i}");
        }
        // 截短、版本不对
        assert_eq!(open(&k, &meta, &blob[..20]), Err(CryptoError::Format));
        let mut b = blob.clone();
        b[0] = 2;
        assert_eq!(open(&k, &meta, &b), Err(CryptoError::UnknownVersion(2)));
        assert_eq!(open(&k, &meta, &[]), Err(CryptoError::Format));
    }

    #[test]
    fn metadata_is_bound() {
        let k = keys();
        let (plain, r, dev) = sample();
        let meta = Meta {
            rid: &r,
            ver: 42,
            device: &dev,
            deleted: false,
        };
        let blob = seal(&k, &meta, &plain);
        // 回放成新版本
        let newer = Meta { ver: 43, ..meta };
        assert_eq!(open(&k, &newer, &blob), Err(CryptoError::Auth));
        // 冒充别的设备
        let other_dev = [8u8; 16];
        let forged = Meta {
            device: &other_dev,
            ..meta
        };
        assert_eq!(open(&k, &forged, &blob), Err(CryptoError::Auth));
        // 说成删除标记
        let del = Meta {
            deleted: true,
            ..meta
        };
        assert_eq!(open(&k, &del, &blob), Err(CryptoError::Auth));
        // 调包：把这条的密文当另一条记录给出去
        let r2 = rid(&k, "term", "绘画");
        let swapped = Meta { rid: &r2, ..meta };
        assert_eq!(open(&k, &swapped, &blob), Err(CryptoError::Auth));
        // 别的同步空间
        let mut other = [0u8; 32];
        other[0] = 1;
        let k2 = SyncKey::from_bytes(other).derive();
        assert_eq!(open(&k2, &meta, &blob), Err(CryptoError::Auth));
    }

    #[test]
    fn a_client_cannot_mislabel_a_record() {
        // 关联数据对得上，但明文里的集合 / 主键算出的 rid 不是它声称的 rid（客户端有 bug）
        let k = keys();
        let (plain, _, dev) = sample();
        let wrong = rid(&k, "term", "别的词");
        let meta = Meta {
            rid: &wrong,
            ver: 1,
            device: &dev,
            deleted: false,
        };
        let blob = seal(&k, &meta, &plain);
        assert_eq!(open(&k, &meta, &blob), Err(CryptoError::Content));
    }

    #[test]
    fn padding_hides_small_length_differences() {
        let k = keys();
        let dev = [1u8; 16];
        let mut sizes = std::collections::BTreeSet::new();
        for n in 0..20 {
            let p = Plain {
                c: "term".into(),
                k: "x".repeat(n),
                d: Some(serde_json::json!({})),
            };
            let r = rid(&k, &p.c, &p.k);
            let m = Meta {
                rid: &r,
                ver: 1,
                device: &dev,
                deleted: false,
            };
            sizes.insert(seal(&k, &m, &p).len());
        }
        assert!(sizes.len() <= 2, "{sizes:?}");
        assert_eq!(unpad(&pad(b"abc")).unwrap(), b"abc");
        let mut bad = pad(b"abc");
        bad[10] = 1;
        assert_eq!(unpad(&bad), Err(CryptoError::Format));
    }

    #[test]
    fn tombstones_have_no_body() {
        let k = keys();
        let dev = [1u8; 16];
        let p = Plain {
            c: "term".into(),
            k: "会话".into(),
            d: None,
        };
        let r = rid(&k, &p.c, &p.k);
        let m = Meta {
            rid: &r,
            ver: 5,
            device: &dev,
            deleted: true,
        };
        let blob = seal(&k, &m, &p);
        assert_eq!(open(&k, &m, &blob).unwrap(), p);
        // 内容不为空却标成删除：客户端 bug，拒收
        let m2 = Meta {
            deleted: false,
            ..m
        };
        let blob2 = seal(&k, &m2, &p);
        assert_eq!(open(&k, &m2, &blob2), Err(CryptoError::Content));
    }

    #[test]
    fn device_info_round_trips() {
        let k = keys();
        let dev = [3u8; 16];
        let info = DeviceInfo {
            name: "MacBook".into(),
            platform: "macos".into(),
        };
        let blob = seal_device(&k, &dev, &info);
        assert_eq!(open_device(&k, &dev, &blob).unwrap(), info);
        assert_eq!(open_device(&k, &[4u8; 16], &blob), Err(CryptoError::Auth));
    }
}
