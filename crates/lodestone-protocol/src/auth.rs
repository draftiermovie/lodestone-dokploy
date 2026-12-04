//! Request signing between the panel and an agent.
//!
//! Every request carries
//!
//! ```text
//! Authorization: Lodestone-HMAC ts=<unix>,nonce=<hex16>,sig=<hex>
//! ```
//!
//! where `sig` is the lowercase hex HMAC-SHA256, keyed with the node token's
//! UTF-8 bytes, of the canonical request (see [`canonical_request`]):
//!
//! ```text
//! METHOD\nPATH?QUERY\nts\nnonce\nhex(sha256(body))
//! ```
//!
//! Streamed request bodies use the literal [`UNSIGNED_PAYLOAD`] instead of
//! the body hash. The agent accepts a timestamp within [`MAX_CLOCK_SKEW`] of
//! its clock and rejects a nonce it has seen in the last [`NONCE_TTL`]
//! ([`NonceCache`]).

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

/// Authorization scheme name.
pub const SCHEME: &str = "Lodestone-HMAC";
/// Body hash placeholder for streamed request bodies.
pub const UNSIGNED_PAYLOAD: &str = "UNSIGNED-PAYLOAD";
/// How far a request's `ts` may be from the agent's clock, either way.
pub const MAX_CLOCK_SKEW: Duration = Duration::from_secs(60);
/// How long a nonce is remembered. Longer than twice the clock skew window,
/// so a nonce cannot be replayed while its timestamp is still accepted.
pub const NONCE_TTL: Duration = Duration::from_secs(120);

type HmacSha256 = Hmac<Sha256>;

/// Why a request was not authenticated. All map to `401 unauthorized`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthError {
    /// No `Authorization` header, another scheme, or malformed parameters.
    Malformed,
    /// `ts` is outside the accepted window.
    Expired,
    /// The signature does not match.
    BadSignature,
    /// The nonce was already used within [`NONCE_TTL`].
    Replayed,
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Malformed => "missing or malformed Authorization header",
            Self::Expired => "request timestamp is outside the accepted window",
            Self::BadSignature => "signature does not match",
            Self::Replayed => "nonce was already used",
        })
    }
}

impl std::error::Error for AuthError {}

/// The parameters of a `Lodestone-HMAC` authorization header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signature {
    /// Unix seconds when the request was signed.
    pub ts: i64,
    /// 16 lowercase hex characters (8 random bytes).
    pub nonce: String,
    /// 64 lowercase hex characters.
    pub sig: String,
}

impl Signature {
    /// The `Authorization` header value.
    pub fn header_value(&self) -> String {
        format!(
            "{SCHEME} ts={},nonce={},sig={}",
            self.ts, self.nonce, self.sig
        )
    }

    /// Parse an `Authorization` header value. Parameters may come in any
    /// order and may have spaces after the commas; each must appear once.
    pub fn parse(header: &str) -> Result<Self, AuthError> {
        let params = header
            .trim()
            .strip_prefix(SCHEME)
            .and_then(|rest| rest.strip_prefix(' '))
            .ok_or(AuthError::Malformed)?;
        let (mut ts, mut nonce, mut sig) = (None, None, None);
        for part in params.split(',') {
            let (key, value) = part.trim().split_once('=').ok_or(AuthError::Malformed)?;
            let slot = match key {
                "ts" => &mut ts,
                "nonce" => &mut nonce,
                "sig" => &mut sig,
                _ => return Err(AuthError::Malformed),
            };
            if slot.replace(value).is_some() {
                return Err(AuthError::Malformed);
            }
        }
        let ts = ts
            .filter(|value| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or(AuthError::Malformed)?;
        let nonce = nonce
            .filter(|value| is_lower_hex(value, 16))
            .ok_or(AuthError::Malformed)?;
        let sig = sig
            .filter(|value| is_lower_hex(value, 64))
            .ok_or(AuthError::Malformed)?;
        Ok(Self {
            ts,
            nonce: nonce.to_string(),
            sig: sig.to_string(),
        })
    }
}

fn is_lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Lowercase hex SHA-256 of a request body (the empty body included).
pub fn body_hash(body: &[u8]) -> String {
    hex::encode(Sha256::digest(body))
}

/// The string that is signed. `method` is upper-cased; `path_and_query` is
/// the request target exactly as sent on the wire (percent-encoding kept),
/// `PATH` alone when there is no query, `PATH?QUERY` otherwise.
pub fn canonical_request(
    method: &str,
    path_and_query: &str,
    ts: i64,
    nonce: &str,
    body_hash: &str,
) -> String {
    format!(
        "{}\n{path_and_query}\n{ts}\n{nonce}\n{body_hash}",
        method.to_ascii_uppercase()
    )
}

fn mac(token: &str, canonical: &str) -> HmacSha256 {
    let mut mac =
        HmacSha256::new_from_slice(token.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(canonical.as_bytes());
    mac
}

/// Current Unix time in seconds.
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// A fresh random nonce: 16 lowercase hex characters.
pub fn new_nonce() -> String {
    format!("{:016x}", rand::random::<u64>())
}

/// A fresh node token: 64 lowercase hex characters (32 random bytes).
pub fn generate_token() -> String {
    format!(
        "{:032x}{:032x}",
        rand::random::<u128>(),
        rand::random::<u128>()
    )
}

/// Sign a request now with a random nonce. `body_hash` is [`body_hash`] of
/// the body, or [`UNSIGNED_PAYLOAD`] for a streamed body.
pub fn sign(token: &str, method: &str, path_and_query: &str, body_hash: &str) -> Signature {
    sign_at(
        token,
        method,
        path_and_query,
        body_hash,
        unix_now(),
        &new_nonce(),
    )
}

/// [`sign`] with an explicit timestamp and nonce.
pub fn sign_at(
    token: &str,
    method: &str,
    path_and_query: &str,
    body_hash: &str,
    ts: i64,
    nonce: &str,
) -> Signature {
    let canonical = canonical_request(method, path_and_query, ts, nonce, body_hash);
    Signature {
        ts,
        nonce: nonce.to_string(),
        sig: hex::encode(mac(token, &canonical).finalize().into_bytes()),
    }
}

/// Check an `Authorization` header against the request, with the default
/// 60 s window and the current time. Does not check the nonce for reuse; pass
/// the returned signature's nonce to [`NonceCache::check`] afterwards.
pub fn verify(
    token: &str,
    header: Option<&str>,
    method: &str,
    path_and_query: &str,
    body_hash: &str,
) -> Result<Signature, AuthError> {
    verify_at(
        token,
        header,
        method,
        path_and_query,
        body_hash,
        unix_now(),
        MAX_CLOCK_SKEW,
    )
}

/// [`verify`] with an explicit clock and window.
pub fn verify_at(
    token: &str,
    header: Option<&str>,
    method: &str,
    path_and_query: &str,
    body_hash: &str,
    now: i64,
    window: Duration,
) -> Result<Signature, AuthError> {
    let signature = Signature::parse(header.ok_or(AuthError::Malformed)?)?;
    let window = i64::try_from(window.as_secs()).unwrap_or(i64::MAX);
    if signature.ts.abs_diff(now) > window.unsigned_abs() {
        return Err(AuthError::Expired);
    }
    let canonical = canonical_request(
        method,
        path_and_query,
        signature.ts,
        &signature.nonce,
        body_hash,
    );
    let expected = hex::decode(&signature.sig).map_err(|_| AuthError::Malformed)?;
    // Constant-time comparison.
    mac(token, &canonical)
        .verify_slice(&expected)
        .map_err(|_| AuthError::BadSignature)?;
    Ok(signature)
}

/// Remembers nonces for [`NONCE_TTL`] and rejects a reused one. Safe to share
/// between request handlers.
#[derive(Debug)]
pub struct NonceCache {
    ttl: i64,
    seen: Mutex<HashMap<String, i64>>,
}

impl Default for NonceCache {
    fn default() -> Self {
        Self::new(NONCE_TTL)
    }
}

impl NonceCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl: i64::try_from(ttl.as_secs()).unwrap_or(i64::MAX),
            seen: Mutex::default(),
        }
    }

    /// Record `nonce` as used now. Fails with [`AuthError::Replayed`] if it
    /// was recorded within the TTL.
    pub fn check(&self, nonce: &str) -> Result<(), AuthError> {
        self.check_at(nonce, unix_now())
    }

    /// [`NonceCache::check`] with an explicit clock.
    pub fn check_at(&self, nonce: &str, now: i64) -> Result<(), AuthError> {
        let mut seen = self
            .seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        seen.retain(|_, at| now.saturating_sub(*at) < self.ttl);
        if seen.contains_key(nonce) {
            return Err(AuthError::Replayed);
        }
        seen.insert(nonce.to_string(), now);
        Ok(())
    }

    /// Number of remembered nonces.
    pub fn len(&self) -> usize {
        self.seen
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const PATH: &str = "/v1/containers/lodestone-mc-1/power";
    const NONCE: &str = "00112233aabbccdd";

    fn header(signature: &Signature) -> String {
        signature.header_value()
    }

    #[test]
    fn matches_a_known_vector() {
        let body = br#"{"action":"start"}"#;
        let hash = body_hash(body);
        assert_eq!(
            canonical_request("post", PATH, 1_700_000_000, NONCE, &hash),
            format!("POST\n{PATH}\n1700000000\n{NONCE}\n{hash}")
        );
        assert_eq!(
            body_hash(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let signature = sign_at(TOKEN, "POST", PATH, &hash, 1_700_000_000, NONCE);
        assert_eq!(
            hash,
            "7a9f8a4e677b8a10f503149539cdddad8d5ebe5a96da7f6aadfbd32e58e25b3f"
        );
        // Computed independently with
        //   printf 'POST\n<path>\n1700000000\n<nonce>\n<hash>' |
        //     openssl dgst -sha256 -hmac "$TOKEN"
        assert_eq!(
            signature.sig,
            "9067308fba3ff1f946493781204c066a2548f5fe7d34dcf4d2c81c506219747a"
        );
        assert_eq!(
            header(&signature),
            format!(
                "Lodestone-HMAC ts=1700000000,nonce={NONCE},sig={}",
                signature.sig
            )
        );
    }

    #[test]
    fn verifies_a_valid_request() {
        let hash = body_hash(b"{}");
        let signature = sign_at(TOKEN, "POST", PATH, &hash, 1_000, NONCE);
        let verified = verify_at(
            TOKEN,
            Some(&header(&signature)),
            "POST",
            PATH,
            &hash,
            1_030,
            MAX_CLOCK_SKEW,
        )
        .unwrap();
        assert_eq!(verified, signature);
    }

    #[test]
    fn signs_with_fresh_nonces() {
        let first = sign(TOKEN, "GET", "/v1/health", &body_hash(b""));
        let second = sign(TOKEN, "GET", "/v1/health", &body_hash(b""));
        assert_ne!(first.nonce, second.nonce);
        assert!(
            verify(
                TOKEN,
                Some(&first.header_value()),
                "GET",
                "/v1/health",
                &body_hash(b"")
            )
            .is_ok()
        );
    }

    #[test]
    fn rejects_expired_and_future_timestamps() {
        let hash = body_hash(b"");
        let signature = sign_at(TOKEN, "GET", PATH, &hash, 1_000, NONCE);
        let check = |now| {
            verify_at(
                TOKEN,
                Some(&header(&signature)),
                "GET",
                PATH,
                &hash,
                now,
                MAX_CLOCK_SKEW,
            )
        };
        assert!(check(1_060).is_ok());
        assert!(check(940).is_ok());
        assert_eq!(check(1_061), Err(AuthError::Expired));
        assert_eq!(check(939), Err(AuthError::Expired));
    }

    #[test]
    fn rejects_tampering() {
        let hash = body_hash(br#"{"action":"start"}"#);
        let signature = sign_at(TOKEN, "POST", PATH, &hash, 1_000, NONCE);
        let value = header(&signature);
        let check = |token: &str, header: &str, method: &str, path: &str, hash: &str| {
            verify_at(
                token,
                Some(header),
                method,
                path,
                hash,
                1_000,
                MAX_CLOCK_SKEW,
            )
        };
        assert!(check(TOKEN, &value, "POST", PATH, &hash).is_ok());
        // Another body, method, path, query or token.
        let other_body = body_hash(br#"{"action":"stop"}"#);
        assert_eq!(
            check(TOKEN, &value, "POST", PATH, &other_body),
            Err(AuthError::BadSignature)
        );
        assert_eq!(
            check(TOKEN, &value, "PUT", PATH, &hash),
            Err(AuthError::BadSignature)
        );
        assert_eq!(
            check(TOKEN, &value, "POST", "/v1/containers/other/power", &hash),
            Err(AuthError::BadSignature)
        );
        assert_eq!(
            check(TOKEN, &value, "POST", &format!("{PATH}?x=1"), &hash),
            Err(AuthError::BadSignature)
        );
        assert_eq!(
            check("wrong-token", &value, "POST", PATH, &hash),
            Err(AuthError::BadSignature)
        );
        assert_eq!(
            check(TOKEN, &value, "POST", PATH, UNSIGNED_PAYLOAD),
            Err(AuthError::BadSignature)
        );
        // Changed header fields.
        let moved_ts = value.replace("ts=1000", "ts=1001");
        assert_eq!(
            check(TOKEN, &moved_ts, "POST", PATH, &hash),
            Err(AuthError::BadSignature)
        );
        let other_nonce = value.replace(NONCE, "ffffffffffffffff");
        assert_eq!(
            check(TOKEN, &other_nonce, "POST", PATH, &hash),
            Err(AuthError::BadSignature)
        );
        let mut flipped = signature.clone();
        let last = if flipped.sig.ends_with('0') { "1" } else { "0" };
        flipped.sig.replace_range(63.., last);
        assert_eq!(
            check(TOKEN, &header(&flipped), "POST", PATH, &hash),
            Err(AuthError::BadSignature)
        );
    }

    #[test]
    fn accepts_unsigned_payload_for_streams() {
        let path = "/v1/containers/c/files/exec?arg=tee&arg=--&arg=%2Fdata%2Fa&stdin=1";
        let signature = sign_at(TOKEN, "POST", path, UNSIGNED_PAYLOAD, 5, NONCE);
        assert!(
            verify_at(
                TOKEN,
                Some(&header(&signature)),
                "POST",
                path,
                UNSIGNED_PAYLOAD,
                5,
                MAX_CLOCK_SKEW
            )
            .is_ok()
        );
    }

    #[test]
    fn rejects_malformed_headers() {
        let sig = "a".repeat(64);
        for value in [
            "".to_string(),
            "Bearer abc".to_string(),
            format!("Lodestone-HMAC ts=1,nonce={NONCE}"),
            format!("Lodestone-HMAC ts=1,nonce=abc,sig={sig}"),
            format!(
                "Lodestone-HMAC ts=1,nonce={},sig={sig}",
                NONCE.to_uppercase()
            ),
            format!("Lodestone-HMAC ts=-1,nonce={NONCE},sig={sig}"),
            format!("Lodestone-HMAC ts=1,ts=2,nonce={NONCE},sig={sig}"),
            format!("Lodestone-HMAC ts=1,nonce={NONCE},sig={sig},extra=1"),
            format!("Lodestone-HMACts=1,nonce={NONCE},sig={sig}"),
        ] {
            assert_eq!(
                Signature::parse(&value),
                Err(AuthError::Malformed),
                "{value}"
            );
        }
        assert_eq!(
            verify_at(TOKEN, None, "GET", PATH, "", 0, MAX_CLOCK_SKEW),
            Err(AuthError::Malformed)
        );
        let parsed =
            Signature::parse(&format!("Lodestone-HMAC sig={sig}, nonce={NONCE}, ts=7")).unwrap();
        assert_eq!(parsed.ts, 7);
    }

    #[test]
    fn rejects_replayed_nonces() {
        let cache = NonceCache::default();
        assert!(cache.check_at(NONCE, 1_000).is_ok());
        assert_eq!(cache.check_at(NONCE, 1_000), Err(AuthError::Replayed));
        assert_eq!(cache.check_at(NONCE, 1_119), Err(AuthError::Replayed));
        assert!(cache.check_at("ffffffffffffffff", 1_119).is_ok());
        // Forgotten after the TTL, which is past the timestamp window anyway.
        assert!(cache.check_at(NONCE, 1_120).is_ok());
        // Old entries are pruned.
        assert!(cache.check_at("0000000000000000", 2_000).is_ok());
        assert_eq!(cache.len(), 1);
    }
}
