use std::process::Command;

use aurelion_core::{DesktopAction, DesktopPlan};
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
    pub fn execute_plan(
        &self,
        plan: &DesktopPlan,
        graph: &SemanticGraph,
    ) -> Result<(), GhostError> {
        for action in &plan.actions {
            self.execute_action(action, graph)?;
        }
        Ok(())
    }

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
                ghost_press(&node.name)
            }
            DesktopAction::SetValue { element_id, value } => {
                let node = require_node(graph, element_id)?;
                ghost_set_value(&node.name, value)
            }
            DesktopAction::Focus { element_id } => {
                let node = require_node(graph, element_id)?;
                ghost_focus(&node.name)
            }
            DesktopAction::Click { .. }
            | DesktopAction::DoubleClick { .. }
            | DesktopAction::Scroll { .. }
            | DesktopAction::Type { .. }
            | DesktopAction::Key { .. } => Err(GhostError::RequiresLiveMode(
                "coordinate or raw keyboard input",
            )),
            DesktopAction::Open { target } => open_in_background(target),
            DesktopAction::Wait { milliseconds } => {
                std::thread::sleep(std::time::Duration::from_millis(u64::from(*milliseconds)));
                Ok(())
            }
            DesktopAction::Annotate { .. } => Ok(()),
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

fn open_in_background(target: &str) -> Result<(), GhostError> {
    #[cfg(target_os = "macos")]
    let status = Command::new("open").args(["-g", target]).status()?;
    #[cfg(target_os = "windows")]
    let status = Command::new("cmd")
        .args(["/C", "start", "", "/B", target])
        .status()?;
    #[cfg(target_os = "linux")]
    let status = Command::new("xdg-open").arg(target).status()?;
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    return Err(GhostError::UnsupportedPlatform);

    if status.success() {
        Ok(())
    } else {
        Err(GhostError::Process(format!("failed to open {target}")))
    }
}

fn ghost_press(element_name: &str) -> Result<(), GhostError> {
    #[cfg(target_os = "macos")]
    {
        ghost_press_macos(element_name)
    }
    #[cfg(target_os = "windows")]
    {
        ghost_press_windows(element_name)
    }
    #[cfg(target_os = "linux")]
    {
        ghost_press_linux(element_name)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = element_name;
        Err(GhostError::UnsupportedPlatform)
    }
}

fn ghost_set_value(element_name: &str, value: &str) -> Result<(), GhostError> {
    #[cfg(target_os = "macos")]
    {
        ghost_set_value_macos(element_name, value)
    }
    #[cfg(target_os = "windows")]
    {
        ghost_set_value_windows(element_name, value)
    }
    #[cfg(target_os = "linux")]
    {
        ghost_set_value_linux(element_name, value)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (element_name, value);
        Err(GhostError::UnsupportedPlatform)
    }
}

fn ghost_focus(element_name: &str) -> Result<(), GhostError> {
    #[cfg(target_os = "macos")]
    {
        ghost_focus_macos(element_name)
    }
    #[cfg(target_os = "windows")]
    {
        ghost_focus_windows(element_name)
    }
    #[cfg(target_os = "linux")]
    {
        ghost_focus_linux(element_name)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = element_name;
        Err(GhostError::UnsupportedPlatform)
    }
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

#[cfg(target_os = "windows")]
fn ghost_press_windows(element_name: &str) -> Result<(), GhostError> {
    let escaped = element_name.replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, '{escaped}')
$el = [System.Windows.Automation.AutomationElement]::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
if ($el) {{
  $pat = $el.GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern)
  $pat.Invoke()
}}
"#
    );
    run_powershell(&script)
}

#[cfg(target_os = "windows")]
fn ghost_set_value_windows(element_name: &str, value: &str) -> Result<(), GhostError> {
    let escaped_name = element_name.replace('\'', "''");
    let escaped_val = value.replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, '{escaped_name}')
$el = [System.Windows.Automation.AutomationElement]::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
if ($el) {{
  $pat = $el.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern)
  $pat.SetValue('{escaped_val}')
}}
"#
    );
    run_powershell(&script)
}

#[cfg(target_os = "windows")]
fn ghost_focus_windows(element_name: &str) -> Result<(), GhostError> {
    let escaped = element_name.replace('\'', "''");
    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
$cond = New-Object System.Windows.Automation.PropertyCondition([System.Windows.Automation.AutomationElement]::NameProperty, '{escaped}')
$el = [System.Windows.Automation.AutomationElement]::RootElement.FindFirst([System.Windows.Automation.TreeScope]::Descendants, $cond)
if ($el) {{ $el.SetFocus() }}
"#
    );
    run_powershell(&script)
}

#[cfg(target_os = "windows")]
fn run_powershell(script: &str) -> Result<(), GhostError> {
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(GhostError::Process(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ))
    }
}

#[cfg(target_os = "linux")]
fn ghost_press_linux(element_name: &str) -> Result<(), GhostError> {
    run_atspi(element_name, "press", "")
}

#[cfg(target_os = "linux")]
fn ghost_set_value_linux(element_name: &str, value: &str) -> Result<(), GhostError> {
    run_atspi(element_name, "set_value", value)
}

#[cfg(target_os = "linux")]
fn ghost_focus_linux(element_name: &str) -> Result<(), GhostError> {
    run_atspi(element_name, "focus", "")
}

#[cfg(target_os = "linux")]
fn run_atspi(element_name: &str, op: &str, value: &str) -> Result<(), GhostError> {
    let script = r#"
import sys, pyatspi
target, op, val = sys.argv[1], sys.argv[2], sys.argv[3]
desktop = pyatspi.Registry.getDesktop(0)
def find(node):
    if node is None:
        return None
    if (node.name or "") == target:
        return node
    for i in range(node.childCount):
        hit = find(node[i])
        if hit is not None:
            return hit
    return None
for app in desktop:
    hit = find(app)
    if hit is not None:
        if op == "press":
            hit.queryAction().doAction(0)
        elif op == "set_value":
            hit.queryEditableText().setTextContents(val)
        elif op == "focus":
            hit.queryComponent().grabFocus()
        break
"#;
    let output = Command::new("python3")
        .args(["-c", script, element_name, op, value])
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
