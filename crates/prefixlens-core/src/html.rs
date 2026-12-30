use crate::ir::AnalysisReport;

/// Escapes JSON strictly for embedding inside an HTML `<script type="application/json">` block.
/// Neutralizes `</script>` breakout, HTML comments, and JS line separators.
pub fn escape_json_for_script_tag(json: &str) -> String {
    let mut out = String::with_capacity(json.len() + 32);
    for ch in json.chars() {
        match ch {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            _ => out.push(ch),
        }
    }
    out
}

/// Injects the escaped JSON report payload into the single-file HTML template placeholder.
/// Fails safe if the template marker is missing by appending a clean JSON script block before `</body>`.
pub fn inject_report_into_html(template: &str, report: &AnalysisReport) -> crate::ir::Result<String> {
    let json = serde_json::to_string(report)?;
    let escaped = escape_json_for_script_tag(&json);
    let placeholder = "/*__PREFIXLENS_BOOTSTRAP_JSON__*/null";
    let payload_tag = format!(
        "<script type=\"application/json\" id=\"prefixlens-data\">{escaped}</script>"
    );

    if template.contains("<!--__PREFIXLENS_DATA__-->") {
        Ok(template.replace("<!--__PREFIXLENS_DATA__-->", &payload_tag))
    } else if template.contains(placeholder) {
        Ok(template.replace(placeholder, &escaped))
    } else if let Some(pos) = template.rfind("</body>") {
        let mut out = String::with_capacity(template.len() + payload_tag.len() + 16);
        out.push_str(&template[..pos]);
        out.push_str(&payload_tag);
        out.push_str(&template[pos..]);
        Ok(out)
    } else {
        Ok(format!("{template}\n{payload_tag}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_escape_neutralizes_breakout_payloads() {
        let evil = r#"{"msg":"</script><script>alert('xss')</script>&\u2028"}"#;
        let esc = escape_json_for_script_tag(evil);
        assert!(!esc.contains("</script>"));
        assert!(!esc.contains("<script>"));
        assert!(esc.contains("\\u003c/script\\u003e"));
        assert!(esc.contains("\\u0026"));
    }
}
