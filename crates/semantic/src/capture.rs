use std::collections::BTreeSet;
use std::process::Command;

use serde::Deserialize;
use thiserror::Error;

use crate::{Rect, Role, SemanticAction, SemanticNode, SemanticSnapshot};

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("accessibility capture is not implemented for this platform")]
    UnsupportedPlatform,
    #[error("failed to start platform accessibility probe: {0}")]
    Launch(#[from] std::io::Error),
    #[error("accessibility probe failed: {0}")]
    Probe(String),
    #[error("invalid accessibility probe output: {0}")]
    Parse(#[from] serde_json::Error),
}

#[derive(Debug, Deserialize)]
struct RawSnapshot {
    app: String,
    window: String,
    elements: Vec<RawElement>,
}

#[derive(Debug, Deserialize)]
struct RawElement {
    role: Option<String>,
    name: Option<String>,
    title: Option<String>,
    value: Option<String>,
    enabled: Option<bool>,
    focused: Option<bool>,
    selected: Option<bool>,
    bounds: Option<[i32; 4]>,
    actions: Option<Vec<String>>,
}

pub fn capture_frontmost(
    revision: u64,
    max_nodes: usize,
) -> Result<SemanticSnapshot, CaptureError> {
    #[cfg(target_os = "macos")]
    {
        capture_macos(revision, max_nodes)
    }
    #[cfg(target_os = "windows")]
    {
        capture_windows(revision, max_nodes)
    }
    #[cfg(target_os = "linux")]
    {
        capture_linux(revision, max_nodes)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (revision, max_nodes);
        Err(CaptureError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "windows")]
fn capture_windows(revision: u64, max_nodes: usize) -> Result<SemanticSnapshot, CaptureError> {
    let limit = max_nodes.clamp(1, 500);
    let script = format!(
        r#"
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
$root = [System.Windows.Automation.AutomationElement]::FocusedElement
if (-not $root) {{ $root = [System.Windows.Automation.AutomationElement]::RootElement }}
$walker = [System.Windows.Automation.TreeWalker]::ControlViewWalker
$win = $root
while ($win -and $win.Current.ControlType -ne [System.Windows.Automation.ControlType]::Window) {{
  $parent = $walker.GetParent($win)
  if (-not $parent -or $parent -eq [System.Windows.Automation.AutomationElement]::RootElement) {{ break }}
  $win = $parent
}}
$all = $win.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$elements = @()
for ($i = 0; $i -lt $all.Count -and $elements.Count -lt {limit}; $i++) {{
  $el = $all.Item($i)
  $cur = $el.Current
  $rect = $cur.BoundingRectangle
  $bounds = $null
  if (-not $rect.IsEmpty) {{
    $bounds = @([int]$rect.X, [int]$rect.Y, [int]$rect.Width, [int]$rect.Height)
  }}
  $elements += [ordered]@{{
    role = $cur.ControlType.ProgrammaticName
    name = $cur.Name
    title = $null
    value = $null
    enabled = $cur.IsEnabled
    focused = $cur.HasKeyboardFocus
    selected = $false
    bounds = $bounds
    actions = @("AXPress")
  }}
}}
[ordered]@{{
  app = [string]$win.Current.ProcessId
  window = [string]$win.Current.Name
  elements = $elements
}} | ConvertTo-Json -Depth 5 -Compress
"#
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()?;
    if !output.status.success() {
        return Err(CaptureError::Probe(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    let raw: RawSnapshot = serde_json::from_slice(&output.stdout)?;
    Ok(convert_snapshot(revision, raw))
}

#[cfg(target_os = "linux")]
fn capture_linux(revision: u64, max_nodes: usize) -> Result<SemanticSnapshot, CaptureError> {
    let limit = max_nodes.clamp(1, 500);
    let script = format!(
        r#"
import json, sys
try:
    import pyatspi
except Exception as exc:
    sys.stderr.write(str(exc))
    sys.exit(2)

desktop = pyatspi.Registry.getDesktop(0)
target_app = ""
target_win = None
for app in desktop:
    if app is None:
        continue
    for win in app:
        if win is None:
            continue
        state = win.getState()
        if state.contains(pyatspi.STATE_ACTIVE):
            target_app = app.name or ""
            target_win = win
            break
    if target_win is not None:
        break

elements = []
def walk(node):
    if node is None or len(elements) >= {limit}:
        return
    try:
        role = node.getRoleName()
        name = node.name or ""
        state = node.getState()
        bounds = None
        try:
            comp = node.queryComponent()
            ext = comp.getExtents(pyatspi.DESKTOP_COORDS)
            bounds = [int(ext.x), int(ext.y), int(ext.width), int(ext.height)]
        except Exception:
            pass
        actions = []
        try:
            act = node.queryAction()
            for idx in range(act.nActions):
                actions.append(act.getName(idx))
        except Exception:
            pass
        elements.append({{
            "role": role,
            "name": name,
            "title": None,
            "value": None,
            "enabled": state.contains(pyatspi.STATE_ENABLED),
            "focused": state.contains(pyatspi.STATE_FOCUSED),
            "selected": state.contains(pyatspi.STATE_SELECTED),
            "bounds": bounds,
            "actions": actions,
        }})
    except Exception:
        pass
    for i in range(node.childCount):
        if len(elements) >= {limit}:
            break
        walk(node[i])

if target_win is not None:
    walk(target_win)

print(json.dumps({{
    "app": target_app,
    "window": target_win.name if target_win is not None else "",
    "elements": elements,
}}))
"#
    );

    let output = Command::new("python3").args(["-c", &script]).output()?;
    if !output.status.success() {
        return Err(CaptureError::Probe(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    let raw: RawSnapshot = serde_json::from_slice(&output.stdout)?;
    Ok(convert_snapshot(revision, raw))
}

#[cfg(target_os = "macos")]
fn capture_macos(revision: u64, max_nodes: usize) -> Result<SemanticSnapshot, CaptureError> {
    let limit = max_nodes.clamp(1, 500);
    let script = format!(
        r#"
const se = Application("System Events");
const proc = se.applicationProcesses.whose({{frontmost: true}})[0];
const wins = proc.windows();
const win = wins.length > 0 ? wins[0] : null;
const raw = win ? win.entireContents() : [];
const out = [];
for (let i = 0; i < raw.length && out.length < {limit}; i++) {{
  const e = raw[i];
  try {{
    const role = e.role();
    const name = e.name();
    const title = e.title();
    let val = null;
    try {{
      const v = e.value();
      if (v !== null && v !== undefined && typeof v !== "object") val = String(v);
    }} catch (_) {{}}
    let bounds = null;
    try {{
      const pos = e.position();
      const sz = e.size();
      if (pos && sz) bounds = [Math.round(pos[0]), Math.round(pos[1]), Math.round(sz[0]), Math.round(sz[1])];
    }} catch (_) {{}}
    let actions = [];
    try {{
      actions = e.actions.name();
    }} catch (_) {{}}
    let enabled = true;
    try {{ enabled = Boolean(e.enabled()); }} catch (_) {{}}
    let focused = false;
    try {{ focused = Boolean(e.focused()); }} catch (_) {{}}
    let selected = false;
    try {{ selected = Boolean(e.selected()); }} catch (_) {{}}
    out.push({{ role, name, title, value: val, enabled, focused, selected, bounds, actions }});
  }} catch (_) {{}}
}}
JSON.stringify({{ app: proc.name(), window: win ? (win.name() || "") : "", elements: out }});
"#
    );

    let output = Command::new("osascript")
        .args(["-l", "JavaScript", "-e", &script])
        .output()?;
    if !output.status.success() {
        return Err(CaptureError::Probe(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }

    let raw: RawSnapshot = serde_json::from_slice(&output.stdout)?;
    Ok(convert_snapshot(revision, raw))
}

fn convert_snapshot(revision: u64, raw: RawSnapshot) -> SemanticSnapshot {
    let mut nodes = Vec::with_capacity(raw.elements.len() + 1);
    nodes.push(SemanticNode {
        id: "w0".into(),
        parent_id: None,
        role: Role::Window,
        name: raw.window.clone(),
        value: None,
        bounds: None,
        enabled: true,
        focused: true,
        selected: false,
        actions: BTreeSet::new(),
    });

    for (index, element) in raw.elements.into_iter().enumerate() {
        let name = element
            .name
            .filter(|value| !value.trim().is_empty())
            .or_else(|| element.title.filter(|value| !value.trim().is_empty()))
            .unwrap_or_default();
        let bounds = element.bounds.and_then(|[x, y, width, height]| {
            Some(Rect {
                x,
                y,
                width: u32::try_from(width).ok()?,
                height: u32::try_from(height).ok()?,
            })
        });
        let actions = element
            .actions
            .unwrap_or_default()
            .into_iter()
            .filter_map(|action| map_action(&action))
            .collect();
        nodes.push(SemanticNode {
            id: format!("e{}", index + 1),
            parent_id: Some("w0".into()),
            role: map_role(element.role.as_deref()),
            name,
            value: element.value,
            bounds,
            enabled: element.enabled.unwrap_or(true),
            focused: element.focused.unwrap_or(false),
            selected: element.selected.unwrap_or(false),
            actions,
        });
    }

    SemanticSnapshot {
        revision,
        application: raw.app,
        window: raw.window,
        nodes,
    }
}

fn map_role(role: Option<&str>) -> Role {
    match role.unwrap_or_default() {
        "AXApplication" => Role::Application,
        "AXWindow" => Role::Window,
        "AXGroup" | "AXToolbar" | "AXScrollArea" => Role::Group,
        "AXButton" | "AXPopUpButton" => Role::Button,
        "AXLink" => Role::Link,
        "AXStaticText" => Role::Text,
        "AXTextField" | "AXTextArea" | "AXSearchField" => Role::TextField,
        "AXCheckBox" => Role::Checkbox,
        "AXRadioButton" => Role::Radio,
        "AXSlider" => Role::Slider,
        "AXMenu" => Role::Menu,
        "AXMenuItem" => Role::MenuItem,
        "AXTab" | "AXTabGroup" => Role::Tab,
        "AXTable" => Role::Table,
        "AXRow" => Role::Row,
        "AXCell" => Role::Cell,
        "AXImage" => Role::Image,
        _ => Role::Unknown,
    }
}

fn map_action(action: &str) -> Option<SemanticAction> {
    match action {
        "AXPress" => Some(SemanticAction::Press),
        "AXIncrement" => Some(SemanticAction::Increment),
        "AXDecrement" => Some(SemanticAction::Decrement),
        "AXShowMenu" => Some(SemanticAction::ShowMenu),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SemanticGraph;

    #[test]
    fn converts_raw_accessibility_payload() {
        let raw: RawSnapshot = serde_json::from_str(
            r#"{
                "app": "Demo",
                "window": "Main",
                "elements": [
                    {
                        "role": "AXButton",
                        "name": "Save",
                        "bounds": [10, 20, 80, 32],
                        "actions": ["AXPress"]
                    }
                ]
            }"#,
        )
        .unwrap();
        let snapshot = convert_snapshot(1, raw);
        let graph = SemanticGraph::from_snapshot(snapshot).unwrap();
        let node = graph.get("e1").unwrap();
        assert_eq!(node.role, Role::Button);
        assert_eq!(node.name, "Save");
        assert!(node.actions.contains(&SemanticAction::Press));
    }
}
