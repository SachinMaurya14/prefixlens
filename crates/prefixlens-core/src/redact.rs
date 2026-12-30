use hmac::{Hmac, Mac};
use regex::Regex;
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

type HmacSha256 = Hmac<Sha256>;

fn api_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:sk-[a-zA-Z0-9_-]{16,}|ghp_[a-zA-Z0-9]{20,}|AKIA[0-9A-Z]{16}|Bearer\s+[a-zA-Z0-9._\-]{16,}|xox[baprs]-[a-zA-Z0-9\-]{16,})").unwrap()
    })
}

fn email_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[a-zA-Z0-9._%+\-]+@[a-zA-Z0-9.\-]+\.[a-zA-Z]{2,}").unwrap())
}

fn ipv4_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b").unwrap()
    })
}

/// Scrubs likely secrets and PII before previews leave local memory.
pub fn scrub_pii(input: &str) -> String {
    let s = api_key_re().replace_all(input, "[REDACTED_SECRET]");
    let s = email_re().replace_all(&s, "[REDACTED_EMAIL]");
    let s = ipv4_re().replace_all(&s, "[REDACTED_IP]");
    s.into_owned()
}

/// Derives a deterministic salt fingerprint (never exposes the raw salt).
pub fn salt_fingerprint(salt: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"prefixlens-salt-fp:");
    hasher.update(salt.as_bytes());
    let digest = hasher.finalize();
    hex::encode(&digest[..8])
}

/// Maps a token ID through HMAC-SHA256 using a per-run salt so tree topology and
/// equality checks stay intact while reversing token identities is infeasible.
pub fn hash_token_id(salt: &str, token_id: u32) -> u32 {
    let mut mac = HmacSha256::new_from_slice(salt.as_bytes()).expect("HMAC accepts any key length");
    mac.update(&token_id.to_le_bytes());
    let result = mac.finalize().into_bytes();
    let val = u32::from_le_bytes([result[0], result[1], result[2], result[3]]);
    (val % 2_000_000) + 1
}

pub fn redact_preview(salt: &str, preview: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(salt.as_bytes()).expect("HMAC accepts any key length");
    mac.update(preview.as_bytes());
    let result = mac.finalize().into_bytes();
    format!("#tok_{}", hex::encode(&result[..4]))
}

pub fn safe_preview(raw: &str, max_chars: usize, redact: bool, salt: &str) -> String {
    if redact {
        redact_preview(salt, raw)
    } else {
        let scrubbed = scrub_pii(raw);
        let flattened = scrubbed.replace('\n', "\\n").replace('\r', "\\r");
        let mut chars = flattened.chars();
        let truncated: String = chars.by_ref().take(max_chars).collect();
        if chars.next().is_some() {
            format!("{truncated}…")
        } else {
            truncated
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_pii_removes_secrets_emails_and_ips() {
        let s = "key=sk-1234567890abcdefghijklmnop mail=ops@example.com ip=10.24.3.9";
        let out = scrub_pii(s);
        assert!(!out.contains("sk-123456"));
        assert!(!out.contains("ops@example.com"));
        assert!(!out.contains("10.24.3.9"));
        assert!(out.contains("[REDACTED_SECRET]"));
        assert!(out.contains("[REDACTED_EMAIL]"));
        assert!(out.contains("[REDACTED_IP]"));
    }

    #[test]
    fn hmac_token_hash_is_deterministic_and_salt_sensitive() {
        assert_eq!(hash_token_id("s1", 42), hash_token_id("s1", 42));
        assert_ne!(hash_token_id("s1", 42), hash_token_id("s2", 42));
    }
}
