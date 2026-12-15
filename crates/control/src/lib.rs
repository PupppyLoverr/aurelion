pub mod ghost;
pub mod undo;

use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use ghost::{GhostController, GhostError};
pub use undo::{ActionUndoLog, UndoEntry};

use aurelion_core::{DesktopAction, DesktopPlan, ScreenBounds, TakeoverTracker};
use aurelion_semantic::{Rect, SemanticGraph};
use enigo::{Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ControlError {
    #[error("invalid desktop plan: {0}")]
    InvalidPlan(#[from] aurelion_core::PlanError),
    #[error("semantic element not found: {0}")]
    MissingElement(String),
    #[error("semantic element has no screen bounds: {0}")]
    MissingBounds(String),
    #[error("input backend failed: {0}")]
    Input(String),
    #[error("unsupported key: {0}")]
    UnsupportedKey(String),
    #[error("failed to open target: {0}")]
    OpenFailed(String),
    #[error("human took control of the cursor; suggest_ghost={suggest_ghost}")]
    HumanTakeover { suggest_ghost: bool },
    #[error("action requires a higher-level adapter: {0}")]
    AdapterRequired(&'static str),
}

pub struct LiveController {
    input: Enigo,
    bounds: ScreenBounds,
    expected_cursor: Option<(i32, i32)>,
    takeover: TakeoverTracker,
    undo: ActionUndoLog,
}

impl LiveController {
    pub fn new(bounds: ScreenBounds) -> Result<Self, ControlError> {
        let input = Enigo::new(&Settings::default())
            .map_err(|error| ControlError::Input(error.to_string()))?;
        Ok(Self {
            input,
            bounds,
            expected_cursor: None,
            takeover: TakeoverTracker::default(),
            undo: ActionUndoLog::default(),
        })
    }

    pub fn undo_log(&self) -> &ActionUndoLog {
        &self.undo
    }

    pub fn undo_last(&mut self, graph: &SemanticGraph) -> Result<Option<UndoEntry>, ControlError> {
        let Some(entry) = self.undo.pop_undo() else {
            return Ok(None);
        };
        self.execute_action(&entry.reverse_action, graph)?;
        Ok(Some(entry))
    }

    pub fn execute(
        &mut self,
        plan: &DesktopPlan,
        graph: &SemanticGraph,
    ) -> Result<(), ControlError> {
        plan.validate(self.bounds)?;
        for action in &plan.actions {
            self.check_human_takeover()?;
            self.undo.record(action, graph);
            self.execute_action(action, graph)?;
        }
        Ok(())
    }

    fn check_human_takeover(&mut self) -> Result<(), ControlError> {
        if let Some((expected_x, expected_y)) = self.expected_cursor
            && let Ok((actual_x, actual_y)) = self.input.location()
        {
            let dx = (actual_x - expected_x).abs();
            let dy = (actual_y - expected_y).abs();
            if dx > 24 || dy > 24 {
                self.expected_cursor = None;
                let now_ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
                    .unwrap_or_default();
                let suggest_ghost = self.takeover.record(now_ms);
                return Err(ControlError::HumanTakeover { suggest_ghost });
            }
        }
        Ok(())
    }

    fn execute_action(
        &mut self,
        action: &DesktopAction,
        graph: &SemanticGraph,
    ) -> Result<(), ControlError> {
        match action {
            DesktopAction::Press { element_id } | DesktopAction::Focus { element_id } => {
                let bounds = self.element_bounds(graph, element_id)?;
                self.click_center(bounds, 1)
            }
            DesktopAction::SetValue { element_id, value } => {
                let bounds = self.element_bounds(graph, element_id)?;
                self.click_center(bounds, 1)?;
                select_all(&mut self.input)?;
                self.input
                    .text(value)
                    .map_err(|error| ControlError::Input(error.to_string()))
            }
            DesktopAction::Click { x, y } => self.click(*x, *y, 1),
            DesktopAction::DoubleClick { x, y } => self.click(*x, *y, 2),
            DesktopAction::Scroll { x, y, delta } => {
                self.input
                    .move_mouse(*x as i32, *y as i32, Coordinate::Abs)
                    .map_err(|error| ControlError::Input(error.to_string()))?;
                self.input
                    .scroll(*delta / 120, enigo::Axis::Vertical)
                    .map_err(|error| ControlError::Input(error.to_string()))
            }
            DesktopAction::Type { text } => self
                .input
                .text(text)
                .map_err(|error| ControlError::Input(error.to_string())),
            DesktopAction::Key { key, modifiers } => {
                send_key_chord(&mut self.input, key, modifiers)
            }
            DesktopAction::Open { target } => open_target(target),
            DesktopAction::Wait { milliseconds } => {
                thread::sleep(Duration::from_millis(u64::from(*milliseconds)));
                Ok(())
            }
            DesktopAction::Annotate { .. } => Err(ControlError::AdapterRequired("annotation")),
        }
    }

    fn element_bounds(
        &self,
        graph: &SemanticGraph,
        element_id: &str,
    ) -> Result<Rect, ControlError> {
        graph
            .get(element_id)
            .ok_or_else(|| ControlError::MissingElement(element_id.into()))?
            .bounds
            .ok_or_else(|| ControlError::MissingBounds(element_id.into()))
    }

    fn click_center(&mut self, bounds: Rect, count: usize) -> Result<(), ControlError> {
        let x = bounds.x + i32::try_from(bounds.width / 2).unwrap_or(i32::MAX);
        let y = bounds.y + i32::try_from(bounds.height / 2).unwrap_or(i32::MAX);
        self.click(
            u32::try_from(x).unwrap_or_default(),
            u32::try_from(y).unwrap_or_default(),
            count,
        )
    }

    fn click(&mut self, x: u32, y: u32, count: usize) -> Result<(), ControlError> {
        self.input
            .move_mouse(x as i32, y as i32, Coordinate::Abs)
            .map_err(|error| ControlError::Input(error.to_string()))?;
        self.expected_cursor = Some((x as i32, y as i32));
        for _ in 0..count {
            self.input
                .button(Button::Left, Direction::Click)
                .map_err(|error| ControlError::Input(error.to_string()))?;
        }
        Ok(())
    }
}

fn open_target(target: &str) -> Result<(), ControlError> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Err(ControlError::OpenFailed("empty target".into()));
    }
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut cmd = Command::new("open");
        if trimmed.contains("://") || trimmed.starts_with('/') {
            cmd.arg(trimmed);
        } else {
            cmd.args(["-a", trimmed]);
        }
        cmd
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut cmd = Command::new("xdg-open");
        cmd.arg(trimmed);
        cmd
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "start", "", trimmed]);
        cmd
    };

    let status = command
        .status()
        .map_err(|error| ControlError::OpenFailed(error.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(ControlError::OpenFailed(format!(
            "open exited with status {status}"
        )))
    }
}

fn send_key_chord(input: &mut Enigo, key: &str, modifiers: &[String]) -> Result<(), ControlError> {
    let parsed_mods = modifiers
        .iter()
        .map(|modifier| parse_modifier(modifier))
        .collect::<Result<Vec<_>, _>>()?;
    let parsed_key = parse_key(key)?;

    for modifier in &parsed_mods {
        input
            .key(*modifier, Direction::Press)
            .map_err(|error| ControlError::Input(error.to_string()))?;
    }
    let click_result = input
        .key(parsed_key, Direction::Click)
        .map_err(|error| ControlError::Input(error.to_string()));
    let mut release_result = Ok(());
    for modifier in parsed_mods.iter().rev() {
        if let Err(error) = input.key(*modifier, Direction::Release) {
            release_result = Err(ControlError::Input(error.to_string()));
        }
    }
    click_result.and(release_result)
}

fn parse_modifier(modifier: &str) -> Result<Key, ControlError> {
    match modifier.to_ascii_lowercase().as_str() {
        "cmd" | "meta" | "super" => Ok(Key::Meta),
        "ctrl" | "control" => Ok(Key::Control),
        "alt" | "option" => Ok(Key::Alt),
        "shift" => Ok(Key::Shift),
        other => Err(ControlError::UnsupportedKey(other.into())),
    }
}

fn parse_key(key: &str) -> Result<Key, ControlError> {
    match key.to_ascii_lowercase().as_str() {
        "enter" | "return" => Ok(Key::Return),
        "tab" => Ok(Key::Tab),
        "space" => Ok(Key::Space),
        "escape" | "esc" => Ok(Key::Escape),
        "backspace" => Ok(Key::Backspace),
        "delete" => Ok(Key::Delete),
        "up" => Ok(Key::UpArrow),
        "down" => Ok(Key::DownArrow),
        "left" => Ok(Key::LeftArrow),
        "right" => Ok(Key::RightArrow),
        "home" => Ok(Key::Home),
        "end" => Ok(Key::End),
        "pageup" => Ok(Key::PageUp),
        "pagedown" => Ok(Key::PageDown),
        other => {
            let mut chars = other.chars();
            match (chars.next(), chars.next()) {
                (Some(character), None) => Ok(Key::Unicode(character)),
                _ => Err(ControlError::UnsupportedKey(other.into())),
            }
        }
    }
}

fn select_all(input: &mut Enigo) -> Result<(), ControlError> {
    #[cfg(target_os = "macos")]
    let modifier = Key::Meta;
    #[cfg(not(target_os = "macos"))]
    let modifier = Key::Control;

    input
        .key(modifier, Direction::Press)
        .map_err(|error| ControlError::Input(error.to_string()))?;
    let result = input
        .key(Key::Unicode('a'), Direction::Click)
        .map_err(|error| ControlError::Input(error.to_string()));
    let release = input
        .key(modifier, Direction::Release)
        .map_err(|error| ControlError::Input(error.to_string()));
    result.and(release)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_keys_and_modifiers() {
        assert_eq!(parse_modifier("cmd").unwrap(), Key::Meta);
        assert_eq!(parse_modifier("option").unwrap(), Key::Alt);
        assert_eq!(parse_key("enter").unwrap(), Key::Return);
        assert_eq!(parse_key("a").unwrap(), Key::Unicode('a'));
        assert!(parse_key("unknown_key").is_err());
    }
}
