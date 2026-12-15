use std::thread;
use std::time::Duration;

use aurelion_core::{DesktopAction, DesktopPlan, ScreenBounds};
use aurelion_semantic::{Rect, SemanticGraph};
use enigo::{Button, Coordinate, Direction, Enigo, Keyboard, Mouse, Settings};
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
    #[error("action requires a higher-level adapter: {0}")]
    AdapterRequired(&'static str),
}

pub struct LiveController {
    input: Enigo,
    bounds: ScreenBounds,
}

impl LiveController {
    pub fn new(bounds: ScreenBounds) -> Result<Self, ControlError> {
        let input = Enigo::new(&Settings::default())
            .map_err(|error| ControlError::Input(error.to_string()))?;
        Ok(Self { input, bounds })
    }

    pub fn execute(
        &mut self,
        plan: &DesktopPlan,
        graph: &SemanticGraph,
    ) -> Result<(), ControlError> {
        plan.validate(self.bounds)?;
        for action in &plan.actions {
            self.execute_action(action, graph)?;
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
            DesktopAction::Wait { milliseconds } => {
                thread::sleep(Duration::from_millis(u64::from(*milliseconds)));
                Ok(())
            }
            DesktopAction::Key { .. } => Err(ControlError::AdapterRequired("key chord")),
            DesktopAction::Open { .. } => Err(ControlError::AdapterRequired("open target")),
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
        for _ in 0..count {
            self.input
                .button(Button::Left, Direction::Click)
                .map_err(|error| ControlError::Input(error.to_string()))?;
        }
        Ok(())
    }
}

fn select_all(input: &mut Enigo) -> Result<(), ControlError> {
    #[cfg(target_os = "macos")]
    let modifier = enigo::Key::Meta;
    #[cfg(not(target_os = "macos"))]
    let modifier = enigo::Key::Control;

    input
        .key(modifier, Direction::Press)
        .map_err(|error| ControlError::Input(error.to_string()))?;
    let result = input
        .key(enigo::Key::Unicode('a'), Direction::Click)
        .map_err(|error| ControlError::Input(error.to_string()));
    let release = input
        .key(modifier, Direction::Release)
        .map_err(|error| ControlError::Input(error.to_string()));
    result.and(release)
}
