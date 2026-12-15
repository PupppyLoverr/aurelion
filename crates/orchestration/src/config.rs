use std::path::PathBuf;

use aurelion_core::DesktopPlan;
use aurelion_integrations::{HarnessProfile, OpenUiNode};
use aurelion_ui_model::{Appearance, ControlMode, ExecutionSpace};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    pub appearance: Appearance,
    pub default_space: ExecutionSpace,
    pub default_mode: ControlMode,
    pub openui_enabled: bool,
    pub vision_allowed: bool,
    pub active_harness: String,
    pub harnesses: Vec<HarnessProfile>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            default_space: ExecutionSpace::Local,
            default_mode: ControlMode::Live,
            openui_enabled: true,
            vision_allowed: false,
            active_harness: "local-llama".into(),
            harnesses: default_harnesses(),
        }
    }
}

fn resolve_devin_binary() -> PathBuf {
    if let Some(home) = std::env::var_os("HOME") {
        let local_bin = PathBuf::from(home).join(".local").join("bin").join("devin");
        if local_bin.exists() {
            return local_bin;
        }
    }
    PathBuf::from("devin")
}

pub fn default_harnesses() -> Vec<HarnessProfile> {
    let profile = |name: &str, program: &str, arguments: &[&str]| HarnessProfile {
        name: name.into(),
        program: PathBuf::from(program),
        arguments: arguments.iter().map(|s| (*s).to_string()).collect(),
        model: None,
        working_directory: None,
        environment: Default::default(),
    };
    vec![
        HarnessProfile {
            name: "devin".into(),
            program: resolve_devin_binary(),
            arguments: vec![
                "--respect-workspace-trust".into(),
                "false".into(),
                "--model".into(),
                "swe-2-1-medium".into(),
                "-p".into(),
                "{prompt}".into(),
            ],
            model: Some("swe-2-1-medium".into()),
            working_directory: None,
            environment: Default::default(),
        },
        profile("codex", "codex", &["exec", "{prompt}"]),
        profile("claude", "claude", &["-p", "{prompt}"]),
        profile("antigravity", "antigravity", &["run", "{prompt}"]),
        profile("opencode", "opencode", &["run", "{prompt}"]),
        profile("pi", "pi", &["-p", "{prompt}"]),
        profile("openclaw", "openclaw", &["agent", "{prompt}"]),
    ]
}

impl AppConfig {
    pub fn default_path() -> PathBuf {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".aurelion")
            .join("config.json")
    }

    pub fn load_or_default(path: &std::path::Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &std::path::Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        std::fs::write(path, body)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DemoPayload {
    pub plan: DesktopPlan,
    pub card: OpenUiNode,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_includes_major_harnesses() {
        let config = AppConfig::default();
        assert!(config.harnesses.iter().any(|h| h.name == "devin"));
        assert!(config.harnesses.iter().any(|h| h.name == "codex"));
        assert!(config.harnesses.iter().any(|h| h.name == "claude"));
        assert!(config.harnesses.iter().any(|h| h.name == "antigravity"));
        assert!(config.harnesses.iter().any(|h| h.name == "opencode"));
        assert!(!config.vision_allowed);
    }
}
