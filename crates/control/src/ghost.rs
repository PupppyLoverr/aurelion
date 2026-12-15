use std::process::Command;

use aurelion_core::DesktopAction;
use aurelion_semantic::{SemanticAction, SemanticGraph, SemanticNode};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GhostError {
    #[error("semantic element not found: {0}")]
    MissingElement(String),
    #[error("element {element_id} does not support ghost action {action}")]
    UnsupportedElementAction {
        element_id: String,
        action: &'static str,
    },
    #[error("action cannot run in Ghost Mode without falling back to Live Cursor: {0}")]
    RequiresLiveMode(&'static str),
    #[error("ghost execution is not implemented for this platform")]
    UnsupportedPlatform,
    #[error("failed to invoke platform accessibility action: {0}")]
    Launch(#[from] std::io::Error),
    #[error("platform accessibility action failed: {0}")]
    Process(String),
}

#[derive(Debug, Clone, Default)]
pub struct GhostController;

impl GhostController {
    pub fn execute_action(
        &self,
        action: &DesktopAction,
        graph: &SemanticGraph,
    ) -> Result<(), GhostError> {
        match action {
            DesktopAction::Press { element_id } => {
                let node = require_node(graph, element_id)?;
                if !node.actions.contains(&SemanticAction::Press) && !node.actions.is_empty() {
                    return Err(GhostError::UnsupportedElementAction {
                        element_id: element_id.clone(),
                        action: "press",
                    });
                }
                ghost_press_macos(&node.name)
            }
            DesktopAction::SetValue { element_id, value } => {
                let node = require_node(graph, element_id)?;
                ghost_set_value_macos(&node.name, value)
            }
            DesktopAction::Focus { element_id } => {
                let node = require_node(graph, element_id)?;
                ghost_focus_macos(&node.name)
            }
            DesktopAction::Click { .. }
            | DesktopAction::DoubleClick { .. }
            | DesktopAction::Scroll { .. }
            | DesktopAction::Type { .. }
            | DesktopAction::Key { .. } => Err(GhostError::RequiresLiveMode(
                "coordinate or raw keyboard input",
            )),
            DesktopAction::Open { .. }
            | DesktopAction::Wait { .. }
            | DesktopAction::Annotate { .. } => Ok(()),
        }
    }
}

fn require_node<'a>(
    graph: &'a SemanticGraph,
    element_id: &str,
) -> Result<&'a SemanticNode, GhostError> {
    graph
        .get(element_id)
        .ok_or_else(|| GhostError::MissingElement(element_id.into()))
}

#[cfg(target_os = "macos")]
fn ghost_press_macos(element_name: &str) -> Result<(), GhostError> {
    let escaped = serde_json::to_string(element_name).unwrap_or_else(|_| "\"\"".into());
    let script = format!(
        r#"
const target = {escaped};
const se = Application("System Events");
const proc = se.applicationProcesses.whose({{frontmost: true}})[0];
const win = proc.windows[0];
const items = win.entireContents();
for (let i = 0; i < items.length; i++) {{
  try {{
    const name = items[i].name() || items[i].title() || "";
    if (name === target) {{
      items[i].actions["AXPress"].perform();
      break;
    }}
  }} catch (_) {{}}
}}
"#
    );
    run_jxa(&script)
}

#[cfg(target_os = "macos")]
fn ghost_set_value_macos(element_name: &str, value: &str) -> Result<(), GhostError> {
    let escaped_name = serde_json::to_string(element_name).unwrap_or_else(|_| "\"\"".into());
    let escaped_val = serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into());
    let script = format!(
        r#"
const target = {escaped_name};
const nextVal = {escaped_val};
const se = Application("System Events");
const proc = se.applicationProcesses.whose({{frontmost: true}})[0];
const win = proc.windows[0];
const items = win.entireContents();
for (let i = 0; i < items.length; i++) {{
  try {{
    const name = items[i].name() || items[i].title() || "";
    if (name === target) {{
      items[i].value = nextVal;
      break;
    }}
  }} catch (_) {{}}
}}
"#
    );
    run_jxa(&script)
}

#[cfg(target_os = "macos")]
fn ghost_focus_macos(element_name: &str) -> Result<(), GhostError> {
    let escaped_name = serde_json::to_string(element_name).unwrap_or_else(|_| "\"\"".into());
    let script = format!(
        r#"
const target = {escaped_name};
const se = Application("System Events");
const proc = se.applicationProcesses.whose({{frontmost: true}})[0];
const win = proc.windows[0];
const items = win.entireContents();
for (let i = 0; i < items.length; i++) {{
  try {{
    const name = items[i].name() || items[i].title() || "";
    if (name === target) {{
      items[i].focused = true;
      break;
    }}
  }} catch (_) {{}}
}}
"#
    );
    run_jxa(&script)
}

#[cfg(not(target_os = "macos"))]
fn ghost_press_macos(_: &str) -> Result<(), GhostError> {
    Err(GhostError::UnsupportedPlatform)
}

#[cfg(not(target_os = "macos"))]
fn ghost_set_value_macos(_: &str, _: &str) -> Result<(), GhostError> {
    Err(GhostError::UnsupportedPlatform)
}

#[cfg(not(target_os = "macos"))]
fn ghost_focus_macos(_: &str) -> Result<(), GhostError> {
    Err(GhostError::UnsupportedPlatform)
}

#[cfg(target_os = "macos")]
fn run_jxa(script: &str) -> Result<(), GhostError> {
    let output = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", script])
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(GhostError::Process(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurelion_semantic::{Role, SemanticNode, SemanticSnapshot};
    use std::collections::BTreeSet;

    #[test]
    fn rejects_coordinate_clicks_in_ghost_mode() {
        let graph = SemanticGraph::from_snapshot(SemanticSnapshot {
            revision: 1,
            application: "Demo".into(),
            window: "Main".into(),
            nodes: vec![SemanticNode {
                id: "w0".into(),
                parent_id: None,
                role: Role::Window,
                name: "Main".into(),
                value: None,
                bounds: None,
                enabled: true,
                focused: true,
                selected: false,
                actions: BTreeSet::new(),
            }],
        })
        .unwrap();
        let err = GhostController
            .execute_action(&DesktopAction::Click { x: 10, y: 10 }, &graph)
            .unwrap_err();
        assert!(matches!(err, GhostError::RequiresLiveMode(_)));
    }
}
