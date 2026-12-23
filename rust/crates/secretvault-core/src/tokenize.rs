//! Text tokenization and local lexical-vector similarity.
//!
//! SecretVault deliberately does not call an external embedding API. The core
//! uses a lightweight, deterministic hashed character/word n-gram vector for
//! local similarity scoring (called "semantic" mode in the UI and API). It is
//! a local lexical similarity signal, not a neural embedding model; this is
//! disclosed in the documentation and limits section.

use std::collections::HashSet;

pub const VECTOR_DIM: usize = 128;

/// Words for the encrypted blind-index. Unicode-aware, lowercase, length >= 2.
pub fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut current_len = 0usize;
    for ch in text.chars().flat_map(|c| c.to_lowercase()) {
        if ch.is_alphanumeric() {
            current.push(ch);
            current_len += 1;
        } else if current_len > 0 {
            if current_len >= 2 {
                out.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
            current_len = 0;
        }
    }
    if current_len >= 2 {
        out.push(current);
    }
    out
}

pub fn unique_tokens(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in tokens(text) {
        if seen.insert(t.clone()) {
            out.push(t);
        }
    }
    out
}

/// Extract explicit #hashtags from text (normalized, without '#').
pub fn hashtags(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in text.split_whitespace() {
        let cleaned =
            raw.trim_matches(|c: char| !c.is_alphanumeric() && c != '#' && c != '_' && c != '-');
        if let Some(tag) = cleaned.strip_prefix('#') {
            let norm = normalize_tag(tag);
            if norm.len() >= 2 && norm.len() <= 40 && seen.insert(norm.clone()) {
                out.push(norm);
            }
        }
    }
    out
}

pub fn normalize_tag(tag: &str) -> String {
    let t = tag.trim().trim_start_matches('#').to_lowercase();
    let mut out = String::new();
    for ch in t.chars() {
        if ch.is_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else if ch.is_whitespace() {
            out.push('-');
        }
    }
    out.trim_matches('-').chars().take(40).collect()
}

const FNV_OFFSET: u32 = 0x811c9dc5;
const FNV_PRIME: u32 = 0x01000193;

#[inline]
fn fnv_step(h: u32, byte: u8) -> u32 {
    (h ^ byte as u32).wrapping_mul(FNV_PRIME)
}

#[inline]
fn fnv_bytes(mut h: u32, bytes: &[u8]) -> u32 {
    for b in bytes {
        h = fnv_step(h, *b);
    }
    h
}

#[inline]
fn hash_word(token: &str) -> usize {
    let h = fnv_bytes(fnv_bytes(FNV_OFFSET, b"w:"), token.as_bytes());
    h as usize
}

#[inline]
fn hash_trigram(w: &[char]) -> usize {
    let mut h = fnv_bytes(FNV_OFFSET, b"g:");
    let mut buf = [0u8; 4];
    for ch in w {
        let s = ch.encode_utf8(&mut buf);
        h = fnv_bytes(h, s.as_bytes());
    }
    h as usize
}

/// Hashed feature vector over word tokens and character trigrams.
/// Accepts already-tokenized lowercase text via `vectorize_tokens`.
pub fn vectorize_tokens(toks: &[String]) -> Vec<f32> {
    let mut vec = vec![0.0f32; VECTOR_DIM];
    let mut chars: Vec<char> = Vec::new();
    for tok in toks {
        vec[hash_word(tok) % VECTOR_DIM] += 1.0;
        chars.clear();
        chars.extend(tok.chars());
        if chars.len() >= 3 {
            for w in chars.windows(3) {
                vec[hash_trigram(w) % VECTOR_DIM] += 0.35;
            }
        }
    }
    let norm: f32 = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 0.0 {
        for v in &mut vec {
            *v /= norm;
        }
    }
    vec
}

/// Hashed feature vector over word tokens and character trigrams.
pub fn vectorize(text: &str) -> Vec<f32> {
    vectorize_tokens(&tokens(text))
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

/// Extract a readable snippet centered on the first matching query token.
pub fn snippet(content: &str, query_terms: &[String], max_chars: usize) -> String {
    let collapsed: String = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }
    let lower = collapsed.to_lowercase();
    let mut byte_pos = 0usize;
    for term in query_terms {
        if term.chars().count() < 2 {
            continue;
        }
        if let Some(pos) = lower.find(term.as_str()) {
            // Convert lowercased byte position back safely using char counts.
            let char_pos = lower[..pos].chars().count();
            let start_char = char_pos.saturating_sub(max_chars / 3);
            let chars: Vec<char> = collapsed.chars().collect();
            let start = start_char.min(chars.len());
            let end = (start + max_chars).min(chars.len());
            let mut s: String = chars[start..end].iter().collect();
            if start > 0 {
                s.insert(0, '…');
            }
            if end < chars.len() {
                s.push('…');
            }
            return s;
        }
        byte_pos = byte_pos.saturating_add(term.len());
    }
    let mut s: String = collapsed.chars().take(max_chars).collect();
    s.push('…');
    let _ = byte_pos;
    s
}

/// Strip control characters from untrusted imported text (keeps newlines/tabs).
pub fn sanitize_text(input: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_chars));
    let mut count = 0usize;
    for ch in input.chars() {
        if count >= max_chars {
            break;
        }
        if ch == '\n' || ch == '\t' || (!ch.is_control() && ch != '\u{0}') {
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// Plain-text extraction for text-like imported files; binary formats are
/// represented by metadata and optional user- or client-provided text.
pub fn extract_text_from_plain_file(bytes: &[u8]) -> Option<String> {
    if bytes.len() > 8 * 1024 * 1024 {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    // Reject files with a high ratio of control bytes (binary disguised as text).
    let control = text
        .chars()
        .filter(|c| c.is_control() && *c != '\n' && *c != '\r' && *c != '\t')
        .count();
    if control > text.len() / 50 {
        return None;
    }
    Some(sanitize_text(text, 2_000_000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer_is_unicode_aware_and_drops_single_chars() {
        let t = tokens("Hello, Wizard-Academy! a #Damage2 日本語");
        assert!(t.contains(&"hello".to_string()));
        assert!(!t.contains(&"wizardacademy".to_string()));
        assert!(t.contains(&"wizard".to_string()));
        assert!(t.contains(&"academy".to_string()));
        assert!(!t.contains(&"a".to_string()));
    }

    #[test]
    fn hashtag_extraction() {
        let tags = hashtags("Combat notes #Wizard_Academy #combat, #a #RPG!");
        assert_eq!(tags, vec!["wizard_academy", "combat", "rpg"]);
    }

    #[test]
    fn vectors_similarity_is_meaningful() {
        let a = vectorize("Wizard Academy combat damage calculation");
        let b = vectorize("combat damage calculation in Wizard Academy");
        let c = vectorize("shopping list milk bread eggs");
        assert!(cosine(&a, &b) > cosine(&a, &c));
        assert!(cosine(&a, &b) > 0.7);
    }

    #[test]
    fn snippet_centers_on_query() {
        let content = "one two three four five six seven eight nine ten eleven twelve";
        let s = snippet(content, &["seven".into()], 20);
        assert!(s.contains("seven"));
        assert!(s.starts_with('…') || s.ends_with('…'));
    }
}
