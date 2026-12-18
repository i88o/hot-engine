use hot_engine::{
    hmac_sha256, sha256, sign, to_hex, validate_secret, validate_signature, verify_signature,
    SignatureStore, MIN_SECRET_LEN, SIGNATURE_HEADER, SIGNATURE_HEX_LEN,
};

const SECRET: &[u8] = b"a-very-long-test-secret-key";

// --------------------------------------------------
// SHA-256
// --------------------------------------------------

#[test]
fn test_sha256_of_empty_input() {
    let digest = sha256(b"");

    assert_eq!(
        to_hex(&digest),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
}

#[test]
fn test_sha256_of_abc() {
    let digest = sha256(b"abc");

    assert_eq!(
        to_hex(&digest),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn test_sha256_of_long_input() {
    let digest = sha256(&vec![b'a'; 1000]);

    assert_eq!(digest.len(), 32);
    assert_eq!(
        to_hex(&digest),
        "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
    );
}

#[test]
fn test_sha256_differs_for_different_input() {
    assert_ne!(sha256(b"a"), sha256(b"b"));
}

// --------------------------------------------------
// HMAC
// --------------------------------------------------

#[test]
fn test_hmac_is_deterministic() {
    assert_eq!(hmac_sha256(SECRET, b"msg"), hmac_sha256(SECRET, b"msg"));
}

#[test]
fn test_hmac_differs_by_secret() {
    assert_ne!(
        hmac_sha256(b"secret-one-long-enough", b"msg"),
        hmac_sha256(b"secret-two-long-enough", b"msg")
    );
}

#[test]
fn test_hmac_differs_by_message() {
    assert_ne!(hmac_sha256(SECRET, b"a"), hmac_sha256(SECRET, b"b"));
}

#[test]
fn test_hmac_handles_long_secret() {
    let long_secret = vec![b'k'; 200];

    assert_eq!(
        hmac_sha256(&long_secret, b"msg"),
        hmac_sha256(&long_secret, b"msg")
    );
}

// --------------------------------------------------
// 签名
// --------------------------------------------------

#[test]
fn test_sign_returns_hex_of_expected_length() {
    let signature = sign(SECRET, "coupon", b"wasm-bytes").unwrap();

    assert_eq!(signature.len(), SIGNATURE_HEX_LEN);
    assert!(signature.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

#[test]
fn test_sign_is_deterministic() {
    assert_eq!(
        sign(SECRET, "coupon", b"wasm").unwrap(),
        sign(SECRET, "coupon", b"wasm").unwrap()
    );
}

#[test]
fn test_sign_differs_by_plugin_id() {
    assert_ne!(
        sign(SECRET, "a", b"wasm").unwrap(),
        sign(SECRET, "b", b"wasm").unwrap()
    );
}

#[test]
fn test_sign_differs_by_content() {
    assert_ne!(
        sign(SECRET, "a", b"wasm-v1").unwrap(),
        sign(SECRET, "a", b"wasm-v2").unwrap()
    );
}

#[test]
fn test_short_secret_is_rejected() {
    assert!(sign(b"short", "a", b"wasm").is_err());
    assert!(validate_secret(b"short").is_err());
    assert!(validate_secret(&vec![b'k'; MIN_SECRET_LEN]).is_ok());
}

#[test]
fn test_empty_plugin_id_is_rejected() {
    assert!(sign(SECRET, "", b"wasm").is_err());
}

#[test]
fn test_verify_accepts_matching_signature() {
    let signature = sign(SECRET, "coupon", b"wasm").unwrap();

    assert!(verify_signature(SECRET, "coupon", b"wasm", &signature).is_ok());
}

#[test]
fn test_verify_rejects_tampered_content() {
    let signature = sign(SECRET, "coupon", b"wasm").unwrap();

    assert!(verify_signature(SECRET, "coupon", b"tampered", &signature).is_err());
}

#[test]
fn test_verify_rejects_wrong_secret() {
    let signature = sign(SECRET, "coupon", b"wasm").unwrap();

    assert!(verify_signature(b"another-long-secret-key", "coupon", b"wasm", &signature).is_err());
}

#[test]
fn test_verify_rejects_wrong_plugin_id() {
    let signature = sign(SECRET, "coupon", b"wasm").unwrap();

    assert!(verify_signature(SECRET, "other", b"wasm", &signature).is_err());
}

#[test]
fn test_verify_accepts_uppercase_signature() {
    let signature = sign(SECRET, "coupon", b"wasm").unwrap();

    assert!(verify_signature(SECRET, "coupon", b"wasm", &signature.to_uppercase()).is_ok());
}

#[test]
fn test_verify_rejects_malformed_signature() {
    assert!(verify_signature(SECRET, "coupon", b"wasm", "abc").is_err());
    assert!(verify_signature(SECRET, "coupon", b"wasm", &"z".repeat(64)).is_err());
}

#[test]
fn test_validate_signature() {
    assert!(validate_signature(&"a".repeat(64)).is_ok());
    assert!(validate_signature(&"a".repeat(63)).is_err());
    assert!(validate_signature(&"g".repeat(64)).is_err());
}

// --------------------------------------------------
// 签名表
// --------------------------------------------------

#[test]
fn test_store_register_and_get() {
    let store = SignatureStore::new();
    let signature = sign(SECRET, "coupon", b"wasm").unwrap();

    store.register("coupon", &signature).unwrap();

    assert_eq!(store.get("coupon").as_deref(), Some(signature.as_str()));
    assert_eq!(store.len(), 1);
}

#[test]
fn test_store_rejects_malformed_signature() {
    let store = SignatureStore::new();

    assert!(store.register("coupon", "not-a-signature").is_err());
}

#[test]
fn test_store_rejects_empty_plugin_id() {
    let store = SignatureStore::new();

    assert!(store.register("", &"a".repeat(64)).is_err());
}

#[test]
fn test_store_verify_accepts_registered_content() {
    let store = SignatureStore::new();

    store
        .register("coupon", sign(SECRET, "coupon", b"wasm").unwrap())
        .unwrap();

    assert!(store.verify(SECRET, "coupon", b"wasm").is_ok());
}

#[test]
fn test_store_verify_rejects_unregistered_plugin() {
    let store = SignatureStore::new();

    assert!(store.verify(SECRET, "coupon", b"wasm").is_err());
}

#[test]
fn test_store_verify_rejects_tampered_content() {
    let store = SignatureStore::new();

    store
        .register("coupon", sign(SECRET, "coupon", b"wasm").unwrap())
        .unwrap();

    assert!(store.verify(SECRET, "coupon", b"tampered").is_err());
}

#[test]
fn test_store_revoke() {
    let store = SignatureStore::new();

    store
        .register("coupon", sign(SECRET, "coupon", b"wasm").unwrap())
        .unwrap();

    assert!(store.revoke("coupon"));
    assert!(!store.revoke("coupon"));
    assert!(store.is_empty());
}

#[test]
fn test_store_plugin_ids_are_sorted() {
    let store = SignatureStore::new();

    store.register("c", &"a".repeat(64)).unwrap();
    store.register("a", &"b".repeat(64)).unwrap();

    assert_eq!(store.plugin_ids(), vec!["a", "c"]);
}

#[test]
fn test_store_clear() {
    let store = SignatureStore::new();

    store.register("a", &"a".repeat(64)).unwrap();
    store.clear();

    assert!(store.is_empty());
}

// --------------------------------------------------
// 文本序列化
// --------------------------------------------------

#[test]
fn test_text_starts_with_header() {
    assert!(SignatureStore::new().to_text().starts_with(SIGNATURE_HEADER));
}

#[test]
fn test_round_trip_through_text() {
    let store = SignatureStore::new();
    let signature = sign(SECRET, "coupon", b"wasm").unwrap();

    store.register("coupon", &signature).unwrap();

    let parsed = SignatureStore::parse(&store.to_text()).unwrap();

    assert_eq!(parsed.get("coupon").as_deref(), Some(signature.as_str()));
    assert!(parsed.verify(SECRET, "coupon", b"wasm").is_ok());
}

#[test]
fn test_parse_rejects_invalid_line() {
    let text = format!("{SIGNATURE_HEADER}\nno-equals-sign\n");

    assert!(SignatureStore::parse(&text).is_err());
}

#[test]
fn test_parse_ignores_comments() {
    let text = format!("{SIGNATURE_HEADER}\n# note\n\na = {}\n", "a".repeat(64));

    let parsed = SignatureStore::parse(&text).unwrap();

    assert_eq!(parsed.len(), 1);
}
