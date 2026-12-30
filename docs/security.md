# Security & Privacy Architecture

- **100% Local-First / Zero Telemetry:** Neither the CLI, Python SDK, nor WASM browser engine sends prompt text, metadata, or telemetry over the network.
- **Air-Gapped Ready:** Single static Rust binary (`prefixlens`) and self-contained offline HTML reports (`--html report.html`) work inside restricted VPCs without external CDN dependencies.
- **Privacy-Safe Redaction (`--redact`):**
  - Strips all raw prompt text prior to bundle serialization.
  - Scrubs secret/PII patterns (`sk-...`, `ghp_...`, `AKIA...`, Bearer tokens, emails, IPv4 addresses) in diagnostic previews.
  - Transforms token IDs with `HMAC-SHA256(per_run_salt, token_id)` so radix tree topology and block-hit rates remain exact without exposing content.
  - Only the truncated SHA-256 fingerprint of the salt is recorded in the bundle.
- **XSS-Safe HTML & Browser Rendering:**
  - Embedded JSON inside single-file HTML reports escapes `<`, `>`, `&`, `U+2028`, and `U+2029` as JSON Unicode escapes (`\u003c`, etc.) to block `</script>` breakout.
  - The React UI renders all untrusted prompt snippets exclusively as escaped text nodes—never via `innerHTML` or `dangerouslySetInnerHTML`.
