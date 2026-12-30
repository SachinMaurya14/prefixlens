use crate::breakers::canonicalize_json;
use crate::ir::{BreakerCategory, LintFinding, RiskLevel};
use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;

fn jinja_dynamic_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)\{\{[^}]*(?:now\(|utcnow\(|datetime|today|uuid|random|request_id|trace_id|timestamp|session_id)[^}]*\}\}").unwrap()
    })
}

fn plain_dynamic_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:current\s+(?:date|time)|timestamp\s*[:=]|request_id\s*[:=]|trace_id\s*[:=]|<system-reminder>)").unwrap()
    })
}

/// Static pre-log linter for prompt templates (`.jinja`, `.txt`, `.md`) and tool schemas (`.json`).
pub fn lint_text(file_name: &str, content: &str) -> Vec<LintFinding> {
    let mut findings = Vec::new();
    let trimmed = content.trim();

    if file_name.ends_with(".json") || trimmed.starts_with('[') || trimmed.starts_with('{') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            let canon = serde_json::to_string(&canonicalize_json(&val)).unwrap_or_default();
            let compact_raw = serde_json::to_string(&val).unwrap_or_default();
            if compact_raw != canon {
                findings.push(LintFinding {
                    file: file_name.to_string(),
                    line: 1,
                    column: 1,
                    rule_code: BreakerCategory::UnsortedJsonKeys.code().to_string(),
                    category: BreakerCategory::UnsortedJsonKeys,
                    severity: RiskLevel::Low,
                    message: "JSON keys or tool definitions are not canonically sorted; serializer order drift will break prefix caching.".to_string(),
                    suggestion: "Sort object keys recursively and order tool arrays alphabetically by tool name before rendering.".to_string(),
                });
            }
        }
    }

    let total_lines = content.lines().count().max(1);
    for (idx, line) in content.lines().enumerate() {
        let line_no = idx + 1;
        let in_prefix_zone = line_no <= (total_lines.min(20).max(5));
        if line.contains('\r') {
            findings.push(LintFinding {
                file: file_name.to_string(),
                line: line_no,
                column: line.len(),
                rule_code: BreakerCategory::WhitespaceOrTemplateDrift.code().to_string(),
                category: BreakerCategory::WhitespaceOrTemplateDrift,
                severity: RiskLevel::Low,
                message: "CRLF line ending detected; mixed OS line endings split cached prefixes.".to_string(),
                suggestion: "Use LF (\\n) consistently across prompt templates.".to_string(),
            });
        }
        if in_prefix_zone {
            if let Some(m) = jinja_dynamic_re().find(line) {
                let lower = m.as_str().to_ascii_lowercase();
                let cat = if lower.contains("uuid")
                    || lower.contains("request_id")
                    || lower.contains("trace_id")
                {
                    BreakerCategory::UuidOrRequestId
                } else {
                    BreakerCategory::IsoTimestamp
                };
                findings.push(LintFinding {
                    file: file_name.to_string(),
                    line: line_no,
                    column: m.start() + 1,
                    rule_code: cat.code().to_string(),
                    category: cat,
                    severity: RiskLevel::Medium,
                    message: format!("Dynamic template expression `{}` near start of prompt invalidates prefix cache.", m.as_str()),
                    suggestion: "Move this dynamic variable into a trailing user/metadata suffix block after static instructions and tools.".to_string(),
                });
            } else if let Some(m) = plain_dynamic_re().find(line) {
                let lower = m.as_str().to_ascii_lowercase();
                let cat = if lower.contains("reminder") {
                    BreakerCategory::SystemReminderInjection
                } else if lower.contains("request_id") || lower.contains("trace_id") {
                    BreakerCategory::UuidOrRequestId
                } else {
                    BreakerCategory::IsoTimestamp
                };
                findings.push(LintFinding {
                    file: file_name.to_string(),
                    line: line_no,
                    column: m.start() + 1,
                    rule_code: cat.code().to_string(),
                    category: cat,
                    severity: RiskLevel::Medium,
                    message: format!("Volatile marker `{}` detected in prefix zone.", m.as_str()),
                    suggestion: "Keep prefix zone strictly static; append dynamic metadata at the end of the prompt.".to_string(),
                });
            }
        }
    }

    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lint_catches_unsorted_json_and_jinja_timestamp() {
        let f1 = lint_text("tools.json", r#"[{"name":"zeta","parameters":{"b":1,"a":2}},{"name":"alpha","parameters":{"d":1,"c":2}}]"#);
        assert!(f1.iter().any(|f| f.category == BreakerCategory::UnsortedJsonKeys));

        let f2 = lint_text("system.jinja", "Current time: {{ utcnow() }}\nrequest_id: {{ uuid() }}\nYou are helpful.");
        assert!(f2.iter().any(|f| f.category == BreakerCategory::IsoTimestamp && f.rule_code == "PL001"));
        assert!(f2.iter().any(|f| f.category == BreakerCategory::UuidOrRequestId && f.rule_code == "PL002"));
    }
}
