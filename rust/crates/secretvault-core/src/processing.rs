//! Deterministic, local memory-processing heuristics.
//!
//! SecretVault does not embed a proprietary AI API. These heuristics extract a
//! summary, entities, explicit decisions, duplicate candidates, and possible
//! contradictions locally. Richer semantic processing is delegated to the
//! user's own MCP-connected AI client, whose writes remain reviewable.

use std::collections::HashSet;

use crate::tokenize::{hashtags, normalize_tag};

const STOPWORDS: &[&str] = &[
    "The",
    "A",
    "An",
    "This",
    "That",
    "These",
    "Those",
    "It",
    "We",
    "I",
    "You",
    "They",
    "He",
    "She",
    "Our",
    "My",
    "Your",
    "Their",
    "Project",
    "Decision",
    "Note",
    "Summary",
    "Task",
    "Todo",
    "Plan",
    "Final",
    "Phase",
    "Document",
    "Section",
    "Chapter",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
    "Yes",
    "No",
    "But",
    "And",
    "Or",
    "If",
    "When",
    "Then",
    "In",
    "On",
    "At",
    "For",
    "To",
    "From",
    "With",
    "As",
    "By",
    "Of",
];

const NEGATIONS: &[&str] = &[
    " not ",
    " no ",
    " never ",
    " without ",
    " isn't ",
    " aren't ",
    " don't ",
    " doesn't ",
    " won't ",
    " cannot ",
    " can't ",
    " isn’t ",
    " aren’t ",
    " don’t ",
    " doesn’t ",
    " won’t ",
];

pub fn extract_summary(content: &str, max_chars: usize) -> String {
    let mut cleaned = String::new();
    for line in content.lines() {
        let t = line
            .trim()
            .trim_start_matches('#')
            .trim_start_matches('-')
            .trim_start_matches('*')
            .trim();
        if t.is_empty() {
            continue;
        }
        let t = t.strip_prefix('>').unwrap_or(t).trim();
        if !cleaned.is_empty() {
            cleaned.push(' ');
        }
        cleaned.push_str(t);
        if cleaned.chars().count() >= max_chars {
            break;
        }
    }
    let cleaned: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.chars().count() <= max_chars {
        return cleaned;
    }
    let truncated: String = cleaned.chars().take(max_chars).collect();
    // Prefer ending on a sentence boundary when reasonably close.
    if let Some(pos) = truncated.rfind(['.', '!', '?', '。']) {
        if truncated[..pos].chars().count() >= max_chars / 2 {
            return truncated[..=pos].to_string();
        }
    }
    format!("{}…", truncated.trim_end())
}

pub fn extract_tags(content: &str, explicit: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tag in explicit {
        let norm = normalize_tag(tag);
        if norm.len() >= 2 && seen.insert(norm.clone()) {
            out.push(norm);
        }
    }
    for tag in hashtags(content) {
        if seen.insert(tag.clone()) {
            out.push(tag);
        }
    }
    out.truncate(24);
    out
}

fn is_name_word(word: &str) -> bool {
    let mut chars = word.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_uppercase() {
        return false;
    }
    let rest_ok = chars.all(|c| c.is_alphanumeric() || c == '-' || c == '&' || c == '\'');
    rest_ok && word.chars().count() >= 3 && word.chars().any(|c| c.is_alphabetic())
}

/// Extract explicit `[[Wiki Links]]` and capitalized multi-word proper nouns.
pub fn extract_entities(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    // Explicit wiki-style links are high-confidence user annotations.
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        if let Some(end) = after.find("]]") {
            let inner = after[..end].trim();
            if inner.chars().count() >= 2 && inner.chars().count() <= 80 {
                let key = inner.to_lowercase();
                if seen.insert(key) {
                    out.push(inner.to_string());
                }
            }
            rest = &after[end + 2..];
        } else {
            break;
        }
    }

    for sentence in text.split(['\n', '.', '!', '?', ';', ':', '。']) {
        let words: Vec<&str> = sentence.split_whitespace().collect();
        let mut i = 0usize;
        while i < words.len() {
            let cleaned: String = words[i]
                .trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '-' | '&' | '\''))
                .to_string();
            if is_name_word(&cleaned) && !STOPWORDS.contains(&cleaned.as_str()) {
                let mut phrase = vec![cleaned];
                let mut j = i + 1;
                while j < words.len() && phrase.len() < 4 {
                    let next: String = words[j]
                        .trim_matches(|c: char| {
                            !c.is_alphanumeric() && c != '-' && c != '&' && c != '\''
                        })
                        .to_string();
                    if is_name_word(&next) && !STOPWORDS.contains(&next.as_str()) {
                        phrase.push(next);
                        j += 1;
                    } else {
                        break;
                    }
                }
                let joined = phrase.join(" ");
                // Single capitalized words are accepted only when they look like
                // acronyms or are not sentence-initial ordinary words.
                let accept = phrase.len() >= 2
                    || joined
                        .chars()
                        .all(|c| c.is_uppercase() || !c.is_alphabetic())
                    || i > 0;
                if accept && joined.chars().count() <= 80 {
                    let key = joined.to_lowercase();
                    if seen.insert(key) {
                        out.push(joined);
                    }
                }
                i = j;
            } else {
                i += 1;
            }
        }
    }
    out.truncate(16);
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionCandidate {
    pub title: String,
    pub content: String,
}

const DECISION_PREFIXES: &[&str] = &[
    "decision:",
    "decided:",
    "final decision:",
    "we decided",
    "decision -",
    "resolution:",
    "outcome:",
    "decision —",
    "agreed:",
];

pub fn extract_decisions(text: &str) -> Vec<DecisionCandidate> {
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.trim().trim_start_matches(['-', '*', '>']).trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        let matched = DECISION_PREFIXES.iter().any(|p| lower.starts_with(p))
            || lower.contains(" we decided to ")
            || lower.contains(" the decision is ");
        if !matched {
            continue;
        }
        let content: String = line.chars().take(2000).collect();
        let title_body: String = line.chars().take(72).collect();
        let title = format!("Decision: {}", title_body.trim());
        if !out.iter().any(|d: &DecisionCandidate| d.content == content) {
            out.push(DecisionCandidate { title, content });
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

pub fn has_negation(text: &str) -> bool {
    let padded = format!(
        " {} ",
        text.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    );
    NEGATIONS.iter().any(|n| padded.contains(n))
}

/// Build a human-readable snippet around the query for conflict evidence.
pub fn evidence_line(title: &str) -> String {
    let t: String = title.chars().take(100).collect();
    format!("Shares concepts with: {t}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_respects_boundaries() {
        let s = extract_summary(
            "# Heading\n\nFirst sentence. Second sentence that is long enough to test truncation.",
            40,
        );
        assert!(s.chars().count() <= 45);
        assert!(s.starts_with("Heading First sentence."));
    }

    #[test]
    fn entities_extract_multiword_and_wiki_links() {
        let e = extract_entities("Project Wizard Academy improves Combat System. [[Damage Calculation]] uses Character Stats. We will test.");
        assert!(e.iter().any(|x| x == "Wizard Academy"));
        assert!(e.iter().any(|x| x == "Combat System"));
        assert!(e.iter().any(|x| x == "Damage Calculation"));
        assert!(e.iter().any(|x| x == "Character Stats"));
        assert!(!e.iter().any(|x| x == "Project"));
    }

    #[test]
    fn decisions_are_detected() {
        let d = extract_decisions(
            "Notes\nDecision: Use SQLite for the vault.\nWe decided to encrypt attachments.",
        );
        assert_eq!(d.len(), 2);
        assert!(d[0].content.contains("SQLite"));
    }

    #[test]
    fn tags_and_negation() {
        let tags = extract_tags("remember #Rust #MCP #rust", &["Memory".into()]);
        assert_eq!(tags, vec!["memory", "rust", "mcp"]);
        assert!(has_negation("We will not ship this"));
        assert!(!has_negation("We will ship this"));
    }
}
