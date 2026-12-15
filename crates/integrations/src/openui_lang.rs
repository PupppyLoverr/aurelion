use std::collections::BTreeMap;

use thiserror::Error;

use crate::{FormField, FormFieldKind, OpenUiError, OpenUiNode};

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OpenUiParseError {
    #[error("OpenUI document is empty")]
    Empty,
    #[error("invalid OpenUI Lang syntax on line {line}: {detail}")]
    Syntax { line: usize, detail: String },
    #[error("OpenUI validation failed: {0}")]
    Validation(#[from] OpenUiError),
}

/// Parses either JSON `OpenUiNode` or compact OpenUI Lang declarations:
/// ```text
/// root = Card("Workspace Ready", [t1, tbl1, c1])
/// t1 = Text("All 35 checks passed")
/// tbl1 = Table("Space|Mode|State", "Local|Live|Ready", "Cloud|Ghost|Paused")
/// c1 = Confirm("ship-1", "Deploy?", "Push release artifacts", "Deploy", false)
/// ```
pub fn parse_openui_lang(input: &str) -> Result<OpenUiNode, OpenUiParseError> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(OpenUiParseError::Empty);
    }
    if trimmed.starts_with('{') {
        let node: OpenUiNode =
            serde_json::from_str(trimmed).map_err(|err| OpenUiParseError::Syntax {
                line: 1,
                detail: err.to_string(),
            })?;
        node.validate()?;
        return Ok(node);
    }

    let mut raw_defs: BTreeMap<String, (usize, String)> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for (idx, line) in trimmed.lines().enumerate() {
        let line_no = idx + 1;
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((lhs, rhs)) = line.split_once('=') else {
            return Err(OpenUiParseError::Syntax {
                line: line_no,
                detail: "expected `id = Component(...)`".into(),
            });
        };
        let id = lhs.trim().to_string();
        if id.is_empty() {
            return Err(OpenUiParseError::Syntax {
                line: line_no,
                detail: "missing node identifier".into(),
            });
        }
        order.push(id.clone());
        raw_defs.insert(id, (line_no, rhs.trim().to_string()));
    }

    let root_key = if raw_defs.contains_key("root") {
        "root".to_string()
    } else {
        order.first().cloned().ok_or(OpenUiParseError::Empty)?
    };
    let node = resolve_node(&root_key, &raw_defs, 0)?;
    node.validate()?;
    Ok(node)
}

fn resolve_node(
    key: &str,
    defs: &BTreeMap<String, (usize, String)>,
    depth: usize,
) -> Result<OpenUiNode, OpenUiParseError> {
    if depth > 16 {
        return Err(OpenUiParseError::Validation(OpenUiError::TooManyNodes));
    }
    let (line, expr) = defs.get(key).ok_or_else(|| OpenUiParseError::Syntax {
        line: 1,
        detail: format!("unknown node reference `{key}`"),
    })?;
    let Some(open) = expr.find('(') else {
        return Err(OpenUiParseError::Syntax {
            line: *line,
            detail: "missing `(` in component call".into(),
        });
    };
    if !expr.ends_with(')') {
        return Err(OpenUiParseError::Syntax {
            line: *line,
            detail: "missing closing `)`".into(),
        });
    }
    let kind = expr[..open].trim();
    let args = split_args(&expr[open + 1..expr.len() - 1]);
    match kind {
        "Text" => {
            let text = unquote(args.first().map(String::as_str).unwrap_or(""));
            Ok(OpenUiNode::Text { text })
        }
        "Card" => {
            let title = unquote(args.first().map(String::as_str).unwrap_or(""));
            let mut children = Vec::new();
            if let Some(list) = args.get(1) {
                let inner = list.trim().trim_start_matches('[').trim_end_matches(']');
                for item in inner.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    children.push(resolve_node(item, defs, depth + 1)?);
                }
            }
            Ok(OpenUiNode::Card { title, children })
        }
        "Table" => {
            let columns: Vec<String> = args
                .first()
                .map(|s| {
                    unquote(s)
                        .split('|')
                        .map(|c| c.trim().to_string())
                        .collect()
                })
                .unwrap_or_default();
            let rows: Vec<Vec<String>> = args
                .iter()
                .skip(1)
                .map(|s| {
                    unquote(s)
                        .split('|')
                        .map(|c| c.trim().to_string())
                        .collect()
                })
                .collect();
            Ok(OpenUiNode::Table { columns, rows })
        }
        "Confirm" => {
            let id = unquote(args.first().map(String::as_str).unwrap_or(""));
            let title = unquote(args.get(1).map(String::as_str).unwrap_or(""));
            let detail = unquote(args.get(2).map(String::as_str).unwrap_or(""));
            let confirm_label = unquote(args.get(3).map(String::as_str).unwrap_or("Confirm"));
            let destructive = args
                .get(4)
                .map(|v| v.trim().eq_ignore_ascii_case("true"))
                .unwrap_or(false);
            Ok(OpenUiNode::Confirm {
                id,
                title,
                detail,
                confirm_label,
                destructive,
            })
        }
        "Form" => {
            let id = unquote(args.first().map(String::as_str).unwrap_or(""));
            let submit_label = unquote(args.get(1).map(String::as_str).unwrap_or("Submit"));
            let fields = args
                .iter()
                .skip(2)
                .map(|raw| {
                    let unquoted = unquote(raw);
                    let parts: Vec<&str> = unquoted.split('|').collect();
                    let fid = parts.first().copied().unwrap_or("field").trim().to_string();
                    let label = parts.get(1).copied().unwrap_or(&fid).trim().to_string();
                    FormField {
                        id: fid,
                        label,
                        kind: FormFieldKind::Text,
                        required: false,
                        value: parts.get(2).map(|v| v.trim().to_string()),
                    }
                })
                .collect();
            Ok(OpenUiNode::Form {
                id,
                fields,
                submit_label,
            })
        }
        other => Err(OpenUiParseError::Syntax {
            line: *line,
            detail: format!("unsupported component `{other}`"),
        }),
    }
}

fn split_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut bracket_depth = 0usize;
    let mut escaped = false;
    for ch in raw.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => {
                current.push(ch);
                escaped = true;
            }
            '"' => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            '[' if !in_quotes => {
                bracket_depth += 1;
                current.push(ch);
            }
            ']' if !in_quotes => {
                bracket_depth = bracket_depth.saturating_sub(1);
                current.push(ch);
            }
            ',' if !in_quotes && bracket_depth == 0 => {
                out.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        out.push(current.trim().to_string());
    }
    out
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed[1..trimmed.len() - 1].replace("\\\"", "\"")
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openui_lang_card_with_table_and_confirm() {
        let doc = r#"
root = Card("Aurelion Mission", [t1, tbl, c1])
t1 = Text("Semantic Graph active")
tbl = Table("Space|Mode", "Local|Live", "Cloud|Ghost")
c1 = Confirm("go", "Run Swarm?", "Dispatch 2 teammates", "Launch", false)
"#;
        let parsed = parse_openui_lang(doc).unwrap();
        match parsed {
            OpenUiNode::Card { title, children } => {
                assert_eq!(title, "Aurelion Mission");
                assert_eq!(children.len(), 3);
            }
            other => panic!("expected card, got {other:?}"),
        }
    }
}
