//! 插件签名校验：用 HMAC-SHA256 风格的密钥摘要确认 wasm 文件来源可信。
//!
//! 指纹只能证明"文件没变"，证明不了"文件是我发的"——攻击者换掉文件后
//! 重新算一遍指纹即可通过校验。本模块引入共享密钥，只有持有密钥的一方能
//! 生成合法签名，从而把"完整性"升级为"来源认证"。
//!
//! 实现为纯 Rust 的 SHA-256 + HMAC，不引入外部依赖。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::RwLock;

use hot_engine_api::{HotEngineError, Result};

/// 签名文本头。
pub const SIGNATURE_HEADER: &str = "# hot-engine signatures v1";

/// 密钥最小长度，过短的密钥可被暴力枚举。
pub const MIN_SECRET_LEN: usize = 16;

/// 签名十六进制长度（SHA-256 输出 32 字节）。
pub const SIGNATURE_HEX_LEN: usize = 64;

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const SHA256_INIT: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// 计算 SHA-256 摘要。
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut state = SHA256_INIT;

    let bit_len = (data.len() as u64).wrapping_mul(8);

    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);

    while padded.len() % 64 != 56 {
        padded.push(0);
    }

    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];

        for (index, word) in chunk.chunks_exact(4).enumerate() {
            w[index] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }

        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);

            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }

        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        let mut f = state[5];
        let mut g = state[6];
        let mut h = state[7];

        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut out = [0u8; 32];

    for (index, word) in state.iter().enumerate() {
        out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }

    out
}

/// 计算 HMAC-SHA256。
pub fn hmac_sha256(secret: &[u8], message: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 64];

    if secret.len() > 64 {
        let digest = sha256(secret);
        key[..32].copy_from_slice(&digest);
    } else {
        key[..secret.len()].copy_from_slice(secret);
    }

    let mut inner = Vec::with_capacity(64 + message.len());
    let mut outer = Vec::with_capacity(64 + 32);

    for byte in key.iter() {
        inner.push(byte ^ 0x36);
    }
    inner.extend_from_slice(message);

    let inner_digest = sha256(&inner);

    for byte in key.iter() {
        outer.push(byte ^ 0x5c);
    }
    outer.extend_from_slice(&inner_digest);

    sha256(&outer)
}

/// 字节转小写十六进制。
pub fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";

    let mut out = String::with_capacity(bytes.len() * 2);

    for byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }

    out
}

/// 校验签名格式。
pub fn validate_signature(signature: &str) -> Result<()> {
    if signature.len() != SIGNATURE_HEX_LEN {
        return Err(HotEngineError::Configuration(format!(
            "signature must be {SIGNATURE_HEX_LEN} hex characters"
        )));
    }

    if !signature.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(HotEngineError::Configuration(
            "signature must be hexadecimal".to_string(),
        ));
    }

    Ok(())
}

/// 校验密钥强度。
pub fn validate_secret(secret: &[u8]) -> Result<()> {
    if secret.len() < MIN_SECRET_LEN {
        return Err(HotEngineError::Configuration(format!(
            "signing secret must be at least {MIN_SECRET_LEN} bytes"
        )));
    }

    Ok(())
}

/// 对插件内容签名。
pub fn sign(secret: &[u8], plugin_id: &str, content: &[u8]) -> Result<String> {
    validate_secret(secret)?;

    if plugin_id.trim().is_empty() {
        return Err(HotEngineError::Configuration(
            "signature requires a non-empty plugin id".to_string(),
        ));
    }

    let mut message = Vec::with_capacity(plugin_id.len() + 1 + content.len());
    message.extend_from_slice(plugin_id.as_bytes());
    message.push(0);
    message.extend_from_slice(content);

    Ok(to_hex(&hmac_sha256(secret, &message)))
}

/// 常量时间比较，避免通过响应时间侧信道推断签名。
pub fn verify_signature(secret: &[u8], plugin_id: &str, content: &[u8], expected: &str) -> Result<()> {
    validate_signature(expected)?;

    let actual = sign(secret, plugin_id, content)?;

    let mut diff = 0u8;

    for (left, right) in actual.bytes().zip(expected.to_ascii_lowercase().bytes()) {
        diff |= left ^ right;
    }

    if diff == 0 {
        Ok(())
    } else {
        Err(HotEngineError::Configuration(format!(
            "plugin '{plugin_id}' signature mismatch"
        )))
    }
}

/// 对文件签名。
pub fn sign_file(secret: &[u8], plugin_id: &str, path: impl AsRef<Path>) -> Result<String> {
    let content = std::fs::read(path.as_ref()).map_err(|error| {
        HotEngineError::Configuration(format!(
            "plugin file is not readable: {}: {error}",
            path.as_ref().display()
        ))
    })?;

    sign(secret, plugin_id, &content)
}

/// 校验文件签名。
pub fn verify_file(
    secret: &[u8],
    plugin_id: &str,
    path: impl AsRef<Path>,
    expected: &str,
) -> Result<()> {
    let content = std::fs::read(path.as_ref()).map_err(|error| {
        HotEngineError::Configuration(format!(
            "plugin file is not readable: {}: {error}",
            path.as_ref().display()
        ))
    })?;

    verify_signature(secret, plugin_id, &content, expected)
}

/// 已登记签名的插件表。
pub struct SignatureStore {
    signatures: RwLock<BTreeMap<String, String>>,
}

impl SignatureStore {
    pub fn new() -> Self {
        Self {
            signatures: RwLock::new(BTreeMap::new()),
        }
    }

    /// 登记插件签名。
    pub fn register(&self, plugin_id: impl Into<String>, signature: impl Into<String>) -> Result<()> {
        let plugin_id = plugin_id.into();
        let signature = signature.into();

        if plugin_id.trim().is_empty() {
            return Err(HotEngineError::Configuration(
                "signature store requires a non-empty plugin id".to_string(),
            ));
        }

        validate_signature(&signature)?;

        let mut signatures = self
            .signatures
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        signatures.insert(plugin_id, signature.to_ascii_lowercase());

        Ok(())
    }

    pub fn get(&self, plugin_id: &str) -> Option<String> {
        self.signatures
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .cloned()
    }

    pub fn revoke(&self, plugin_id: &str) -> bool {
        let mut signatures = self
            .signatures
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        signatures.remove(plugin_id).is_some()
    }

    /// 用已登记签名校验插件内容。
    pub fn verify(&self, secret: &[u8], plugin_id: &str, content: &[u8]) -> Result<()> {
        let expected = self.get(plugin_id).ok_or_else(|| {
            HotEngineError::Configuration(format!(
                "plugin '{plugin_id}' has no registered signature"
            ))
        })?;

        verify_signature(secret, plugin_id, content, &expected)
    }

    pub fn len(&self) -> usize {
        self.signatures
            .read()
            .map(|signatures| signatures.len())
            .unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn plugin_ids(&self) -> Vec<String> {
        self.signatures
            .read()
            .map(|signatures| signatures.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear(&self) {
        let mut signatures = self
            .signatures
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        signatures.clear();
    }

    pub fn to_text(&self) -> String {
        let signatures = self
            .signatures
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let mut out = String::new();

        out.push_str(SIGNATURE_HEADER);
        out.push('\n');

        for (plugin_id, signature) in signatures.iter() {
            out.push_str(&format!("{plugin_id} = {signature}\n"));
        }

        out
    }

    pub fn parse(text: &str) -> Result<Self> {
        let store = Self::new();

        for (index, raw_line) in text.lines().enumerate() {
            let line = raw_line.trim();

            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let (plugin_id, signature) = line.split_once('=').ok_or_else(|| {
                HotEngineError::Configuration(format!(
                    "invalid signature line {}: {line}",
                    index + 1
                ))
            })?;

            store.register(plugin_id.trim(), signature.trim())?;
        }

        Ok(store)
    }
}

impl Default for SignatureStore {
    fn default() -> Self {
        Self::new()
    }
}
