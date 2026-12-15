use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenBounds {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DesktopAction {
    Press {
        element_id: String,
    },
    SetValue {
        element_id: String,
        value: String,
    },
    Focus {
        element_id: String,
    },
    Click {
        x: u32,
        y: u32,
    },
    DoubleClick {
        x: u32,
        y: u32,
    },
    Scroll {
        x: u32,
        y: u32,
        delta: i32,
    },
    Type {
        text: String,
    },
    Key {
        key: String,
        modifiers: Vec<String>,
    },
    Open {
        target: String,
    },
    Wait {
        milliseconds: u16,
    },
    Annotate {
        element_id: String,
        label: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopPlan {
    pub message: String,
    pub actions: Vec<DesktopAction>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PlanError {
    #[error("a plan must have a user-facing message")]
    EmptyMessage,
    #[error("a plan may contain at most {0} actions")]
    TooManyActions(usize),
    #[error("coordinate ({x}, {y}) is outside {width}x{height}")]
    OutOfBounds {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    #[error("scroll delta must be between -3000 and 3000 and cannot be zero")]
    InvalidScroll,
    #[error("wait must be between 1 and 2000 milliseconds")]
    InvalidWait,
    #[error("typed text must be a single line of at most 4000 characters")]
    InvalidText,
    #[error("unsupported or dangerous key chord")]
    DangerousKey,
    #[error("element id cannot be empty")]
    EmptyElement,
}

impl DesktopPlan {
    pub const MAX_ACTIONS: usize = 10;

    pub fn validate(&self, bounds: ScreenBounds) -> Result<(), PlanError> {
        if self.message.trim().is_empty() {
            return Err(PlanError::EmptyMessage);
        }
        if self.actions.len() > Self::MAX_ACTIONS {
            return Err(PlanError::TooManyActions(Self::MAX_ACTIONS));
        }

        for action in &self.actions {
            match action {
                DesktopAction::Click { x, y }
                | DesktopAction::DoubleClick { x, y }
                | DesktopAction::Scroll { x, y, .. } => {
                    if *x >= bounds.width || *y >= bounds.height {
                        return Err(PlanError::OutOfBounds {
                            x: *x,
                            y: *y,
                            width: bounds.width,
                            height: bounds.height,
                        });
                    }
                }
                _ => {}
            }

            match action {
                DesktopAction::Press { element_id }
                | DesktopAction::Focus { element_id }
                | DesktopAction::Annotate { element_id, .. }
                | DesktopAction::SetValue { element_id, .. }
                    if element_id.trim().is_empty() =>
                {
                    return Err(PlanError::EmptyElement);
                }
                DesktopAction::Scroll { delta, .. }
                    if *delta == 0 || !(-3000..=3000).contains(delta) =>
                {
                    return Err(PlanError::InvalidScroll);
                }
                DesktopAction::Wait { milliseconds } if !(1..=2000).contains(milliseconds) => {
                    return Err(PlanError::InvalidWait);
                }
                DesktopAction::Type { text }
                    if text.is_empty() || text.chars().count() > 4000 || text.contains('\n') =>
                {
                    return Err(PlanError::InvalidText);
                }
                DesktopAction::Key { key, modifiers } if is_dangerous_key(key, modifiers) => {
                    return Err(PlanError::DangerousKey);
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn is_dangerous_key(key: &str, modifiers: &[String]) -> bool {
    let key = key.to_ascii_lowercase();
    let has = |needle: &str| {
        modifiers
            .iter()
            .any(|item| item.eq_ignore_ascii_case(needle))
    };
    (key == "q" && has("cmd"))
        || (key == "f4" && has("alt"))
        || !modifiers
            .iter()
            .all(|item| ["cmd", "ctrl", "alt", "option", "shift"].contains(&item.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> ScreenBounds {
        ScreenBounds {
            width: 1440,
            height: 900,
        }
    }

    #[test]
    fn validates_semantic_actions() {
        let plan = DesktopPlan {
            message: "Opening Export".into(),
            actions: vec![DesktopAction::Press {
                element_id: "e5".into(),
            }],
        };
        assert_eq!(plan.validate(bounds()), Ok(()));
    }

    #[test]
    fn rejects_out_of_bounds_clicks() {
        let plan = DesktopPlan {
            message: "Clicking".into(),
            actions: vec![DesktopAction::Click { x: 1440, y: 1 }],
        };
        assert!(matches!(
            plan.validate(bounds()),
            Err(PlanError::OutOfBounds { .. })
        ));
    }

    #[test]
    fn rejects_quit_shortcut() {
        let plan = DesktopPlan {
            message: "No".into(),
            actions: vec![DesktopAction::Key {
                key: "q".into(),
                modifiers: vec!["cmd".into()],
            }],
        };
        assert_eq!(plan.validate(bounds()), Err(PlanError::DangerousKey));
    }
}
