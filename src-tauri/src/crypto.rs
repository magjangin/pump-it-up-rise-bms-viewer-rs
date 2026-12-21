use std::fs;
use std::path::Path;
use std::sync::OnceLock;

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use hmac::Hmac;
use pbkdf2::pbkdf2;
use sha1::Sha1;
use sha2::{Digest, Sha256};

type Aes256CbcDec = cbc::Decryptor<aes::Aes256>;

const SALT_VALUE: i64 = 7154828076139744524;
const PASSWORD: &str = "qoffbzleheocnd654.krerkxdmsrjsjgdjtj";

static KEY_IV: OnceLock<([u8; 32], [u8; 16])> = OnceLock::new();

fn key_iv() -> &'static ([u8; 32], [u8; 16]) {
    KEY_IV.get_or_init(|| {
        let salt = SALT_VALUE.to_le_bytes();
        let mut derived = [0u8; 48];
        pbkdf2::<Hmac<Sha1>>(PASSWORD.as_bytes(), &salt, 1000, &mut derived)
            .expect("PBKDF2 key derivation failed");
        let mut key = [0u8; 32];
        let mut iv = [0u8; 16];
        key.copy_from_slice(&derived[..32]);
        iv.copy_from_slice(&derived[32..48]);
        (key, iv)
    })
}

/// SHA-256(prefix + origin_str) 대문자 HEX 반환 (`Convert.ToHexString` 호환)
pub fn get_hash_str(prefix: &str, origin_str: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prefix.as_bytes());
    hasher.update(origin_str.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{:02X}", b);
    }
    hex
}

/// AES-256-CBC / PKCS7 복호화
pub fn decrypt_bytes(encrypted: &[u8]) -> Result<Vec<u8>, String> {
    if encrypted.is_empty() || !encrypted.len().is_multiple_of(16) {
        return Err(format!(
            "암호화 데이터 크기가 AES 블록(16B) 배수가 아닙니다: {}B",
            encrypted.len()
        ));
    }
    let (key, iv) = key_iv();
    let dec = Aes256CbcDec::new(key.into(), iv.into());
    dec.decrypt_padded_vec_mut::<Pkcs7>(encrypted)
        .map_err(|e| format!("AES-256-CBC 복호화 실패: {e}"))
}

pub fn decrypt_file(path: &Path) -> Result<Vec<u8>, String> {
    let encrypted =
        fs::read(path).map_err(|e| format!("파일 읽기 실패 ({}): {e}", path.display()))?;
    decrypt_bytes(&encrypted)
}
