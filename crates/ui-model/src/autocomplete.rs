use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SuggestionKind {
    Command,
    Teammate,
    Context,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub kind: SuggestionKind,
    pub insert: String,
    pub description: String,
}

const SLASH_COMMANDS: &[(&str, &str)] = &[
    ("/swarm", "Run parallel teammates across spaces"),
    ("/megacook", "Autonomous end-to-end execution"),
    ("/ultrasweep", "Clean up and triage tabs, inbox, and tasks"),
    ("/teach", "Guided step-by-step screen annotations"),
    ("/ghost", "Switch to background Ghost Mode"),
    ("/live", "Switch to Live Cursor control"),
    ("/record", "Record a workflow to compile into a macro"),
    ("/research", "Deep research across tabs and sources"),
    ("/ship", "Verify, package, and prepare release"),
    ("/focus", "Silence distractions and hold one task"),
    ("/vm", "Route work to isolated Local VM"),
    ("/cloud", "Route work to Cloud machine"),
    ("/status", "Show active tasks and mode"),
    ("/pause", "Pause current execution"),
    ("/resume", "Resume paused execution"),
    ("/stop", "Immediately stop all agent actions"),
    ("/undo", "Undo the last reversible action"),
    ("/model", "Switch active harness or model"),
    ("/space", "Switch execution space"),
    ("/memory", "Inspect or save local memory"),
    ("/voice", "Toggle local voice input and speech"),
    ("/ui", "Adjust theme, blur, opacity, or layout"),
    ("/clip", "Save a short demo clip"),
    ("/reset", "Clear current session state"),
    ("/help", "List available commands"),
];

const DEFAULT_TEAMMATES: &[(&str, &str)] = &[
    ("@atlas", "Systems and code execution"),
    ("@nova", "Research, synthesis, and planning"),
    ("@pixel", "UI/UX, design, and visual review"),
    ("@ops", "VMs, cloud machines, and releases"),
    ("@all", "Broadcast to every teammate"),
];

const DEFAULT_CONTEXTS: &[(&str, &str)] = &[
    ("#window", "Active application window"),
    ("#tab", "Current browser tab"),
    ("#clipboard", "System clipboard"),
    ("#file", "Attach a local file"),
    ("#vm", "Local VM workspace"),
    ("#cloud", "Cloud machine workspace"),
    ("#screen", "One-shot explicit vision capture"),
    ("#gmail", "Composio Gmail toolkit"),
    ("#slack", "Composio Slack toolkit"),
    ("#github", "Composio GitHub toolkit"),
    ("#notion", "Composio Notion toolkit"),
    ("#linear", "Composio Linear toolkit"),
    ("#calendar", "Composio Calendar toolkit"),
    ("#drive", "Composio Drive toolkit"),
];

pub fn suggest_for_draft(draft: &str, limit: usize) -> Vec<Suggestion> {
    let token = draft.split_whitespace().next_back().unwrap_or("");
    if token.is_empty() || limit == 0 {
        return Vec::new();
    }
    let lowered = token.to_ascii_lowercase();
    let (kind, pool): (SuggestionKind, &[(&str, &str)]) = if lowered.starts_with('/') {
        (SuggestionKind::Command, SLASH_COMMANDS)
    } else if lowered.starts_with('@') {
        (SuggestionKind::Teammate, DEFAULT_TEAMMATES)
    } else if lowered.starts_with('#') {
        (SuggestionKind::Context, DEFAULT_CONTEXTS)
    } else {
        return Vec::new();
    };

    pool.iter()
        .filter(|(label, _)| label.starts_with(&lowered) || label.contains(&lowered[1..]))
        .take(limit)
        .map(|(label, description)| Suggestion {
            kind: kind.clone(),
            insert: (*label).to_string(),
            description: (*description).to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_slash_at_and_hash_tokens() {
        let slash = suggest_for_draft("/sw", 5);
        assert!(slash.iter().any(|s| s.insert == "/swarm"));

        let at = suggest_for_draft("ask @no", 5);
        assert!(at.iter().any(|s| s.insert == "@nova"));

        let hash = suggest_for_draft("check #git", 5);
        assert!(hash.iter().any(|s| s.insert == "#github"));
    }
}
