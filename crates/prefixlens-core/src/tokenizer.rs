use crate::ir::TokenizerMode;
use blake3::Hasher;

/// Pure-Rust deterministic tokenizer ensuring identical token IDs across CLI, Python, and WASM.
/// Supports boundary-merge sensitivity (adjacent whitespace/word merges behave like BPE merges).
#[derive(Debug, Clone, Copy)]
pub struct DeterministicTokenizer {
    mode: TokenizerMode,
}

impl DeterministicTokenizer {
    pub fn new(mode: TokenizerMode) -> Self {
        Self { mode }
    }

    pub fn label(&self) -> &'static str {
        match self.mode {
            TokenizerMode::DeterministicSubword => "deterministic-subword (pure-rust)",
            TokenizerMode::Lexical => "lexical-whitespace (pure-rust)",
        }
    }

    pub fn tokenize(&self, text: &str) -> Vec<u32> {
        match self.mode {
            TokenizerMode::DeterministicSubword => self.tokenize_subword(text),
            TokenizerMode::Lexical => self.tokenize_lexical(text),
        }
    }

    pub fn tokenize_with_text(&self, text: &str) -> Vec<(u32, String)> {
        let pieces = match self.mode {
            TokenizerMode::DeterministicSubword => self.split_subword(text),
            TokenizerMode::Lexical => self.split_lexical(text),
        };
        pieces
            .into_iter()
            .map(|p| (stable_token_id(&p), p))
            .collect()
    }

    /// Mimics BPE-style pre-tokenization + 4-char subword chunking for long identifiers/words,
    /// attaching leading single spaces to word starts so boundary whitespace merges faithfully.
    fn split_subword(&self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let bytes = text.as_bytes();
        let mut i = 0;
        let len = bytes.len();

        while i < len {
            let ch = text[i..].chars().next().unwrap();
            let start = i;

            // Attach a single leading space to an immediately following ASCII word/number,
            // mirroring cl100k/o200k/Llama-3 pre-tokenization behavior.
            if ch == ' ' {
                let next_i = i + ch.len_utf8();
                if next_i < len {
                    let nch = text[next_i..].chars().next().unwrap();
                    if nch.is_alphanumeric() {
                        i = next_i;
                        while i < len {
                            let c = text[i..].chars().next().unwrap();
                            if c.is_alphanumeric() {
                                i += c.len_utf8();
                                // Break long identifiers into subword chunks (approx 5-7 chars)
                                if i - start >= 8 && text[i..].chars().next().is_some_and(|x| x.is_alphanumeric()) {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                        out.push(text[start..i].to_string());
                        continue;
                    }
                }
            }

            if ch == '\r' || ch == '\n' {
                while i < len {
                    let c = text[i..].chars().next().unwrap();
                    if c == '\r' || c == '\n' {
                        i += c.len_utf8();
                    } else {
                        break;
                    }
                }
                out.push(text[start..i].to_string());
            } else if ch.is_whitespace() {
                while i < len {
                    let c = text[i..].chars().next().unwrap();
                    if c.is_whitespace() && c != '\r' && c != '\n' {
                        i += c.len_utf8();
                        if i - start >= 8 {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                out.push(text[start..i].to_string());
            } else if ch.is_alphanumeric() {
                let is_num = ch.is_ascii_digit();
                while i < len {
                    let c = text[i..].chars().next().unwrap();
                    if (is_num && c.is_ascii_digit()) || (!is_num && c.is_alphanumeric()) {
                        i += c.len_utf8();
                        let max_chunk = if is_num { 3 } else { 7 };
                        if i - start >= max_chunk {
                            break;
                        }
                    } else {
                        break;
                    }
                }
                out.push(text[start..i].to_string());
            } else {
                // Punctuation runs up to 2 bytes/chars unless distinct braces/quotes
                i += ch.len_utf8();
                if i < len && matches!(ch, '-' | '=' | '/' | ':' | '.' | '_') {
                    let nch = text[i..].chars().next().unwrap();
                    if nch == ch {
                        i += nch.len_utf8();
                    }
                }
                out.push(text[start..i].to_string());
            }
        }
        out
    }

    fn split_lexical(&self, text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut in_ws = None;
        for ch in text.chars() {
            let ws = ch.is_whitespace();
            match in_ws {
                None => {
                    in_ws = Some(ws);
                    cur.push(ch);
                }
                Some(prev_ws) if prev_ws == ws => {
                    if !ws && !ch.is_alphanumeric() {
                        out.push(std::mem::take(&mut cur));
                        out.push(ch.to_string());
                        in_ws = None;
                    } else {
                        cur.push(ch);
                    }
                }
                Some(_) => {
                    out.push(std::mem::take(&mut cur));
                    in_ws = Some(ws);
                    cur.push(ch);
                }
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        out
    }

    fn tokenize_subword(&self, text: &str) -> Vec<u32> {
        self.split_subword(text)
            .into_iter()
            .map(|p| stable_token_id(&p))
            .collect()
    }

    fn tokenize_lexical(&self, text: &str) -> Vec<u32> {
        self.split_lexical(text)
            .into_iter()
            .map(|p| stable_token_id(&p))
            .collect()
    }
}

pub fn stable_token_id(piece: &str) -> u32 {
    let mut hasher = Hasher::new();
    hasher.update(piece.as_bytes());
    let hash = hasher.finalize();
    let bytes = hash.as_bytes();
    let raw = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    // Reserve 0 for sentinel/separator and keep IDs within realistic vocab range (1..=2_000_000)
    (raw % 2_000_000) + 1
}

/// Renders a canonical token boundary preview for adjacent segments so we can warn when
/// missing delimiters cause BPE-style boundary token merging.
pub fn detect_boundary_merge(
    tokenizer: &DeterministicTokenizer,
    left: &str,
    right: &str,
) -> Option<(usize, usize, i64)> {
    if left.is_empty() || right.is_empty() {
        return None;
    }
    let l_toks = tokenizer.tokenize(left);
    let r_toks = tokenizer.tokenize(right);
    let combined = format!("{left}{right}");
    let c_toks = tokenizer.tokenize(&combined);
    let separate_len = l_toks.len() + r_toks.len();
    let merged_len = c_toks.len();
    let ids_match = separate_len == merged_len
        && l_toks
            .iter()
            .chain(r_toks.iter())
            .zip(c_toks.iter())
            .all(|(a, b)| a == b);
    if !ids_match {
        Some((separate_len, merged_len, merged_len as i64 - separate_len as i64))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subword_tokenizer_is_deterministic_and_sensitive_to_boundary_merges() {
        let tok = DeterministicTokenizer::new(TokenizerMode::DeterministicSubword);
        let a = tok.tokenize("You are a helpful assistant.");
        let b = tok.tokenize("You are a helpful assistant.");
        assert_eq!(a, b);
        assert!(detect_boundary_merge(&tok, "prefix", "user").is_some());
        assert!(detect_boundary_merge(&tok, "prefix\n", "user").is_none());
    }
}
