pub mod autocomplete;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use autocomplete::{Suggestion, SuggestionKind, suggest_for_draft};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeKind {
    LiquidGlass,
    FrostedGlass,
    Acrylic,
    Black,
    Normal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub surface: u32,
    pub input: u32,
    pub border: u32,
    pub text: u32,
    pub muted_text: u32,
    pub accent: u32,
}

impl ThemeKind {
    pub const ALL: [Self; 5] = [
        Self::LiquidGlass,
        Self::FrostedGlass,
        Self::Acrylic,
        Self::Black,
        Self::Normal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::LiquidGlass => "Liquid Glass",
            Self::FrostedGlass => "Frosted Glass",
            Self::Acrylic => "Acrylic",
            Self::Black => "Black",
            Self::Normal => "Normal",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            Self::LiquidGlass => ThemePalette {
                surface: 0x1c1e22d9,
                input: 0xffffff0f,
                border: 0xffffff28,
                text: 0xf7f8faff,
                muted_text: 0xffffff8a,
                accent: 0x1ca3ecff,
            },
            Self::FrostedGlass => ThemePalette {
                surface: 0xeef2f5d9,
                input: 0xffffff70,
                border: 0xffffffb0,
                text: 0x17191cff,
                muted_text: 0x17191c99,
                accent: 0x2176ffff,
            },
            Self::Acrylic => ThemePalette {
                surface: 0x20242bd9,
                input: 0xffffff12,
                border: 0x9fb9d338,
                text: 0xf6f8faff,
                muted_text: 0xcbd4dcaa,
                accent: 0x66aefcff,
            },
            Self::Black => ThemePalette {
                surface: 0x050505ff,
                input: 0x111111ff,
                border: 0x2a2a2aff,
                text: 0xffffffff,
                muted_text: 0xa0a0a0ff,
                accent: 0xffffffff,
            },
            Self::Normal => ThemePalette {
                surface: 0xf5f5f5ff,
                input: 0xffffffff,
                border: 0xd9d9d9ff,
                text: 0x171717ff,
                muted_text: 0x6f6f6fff,
                accent: 0x2f6fedff,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionSpace {
    Local,
    LocalVm,
    Cloud,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlMode {
    Live,
    Ghost,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    pub theme: ThemeKind,
    pub blur: u8,
    pub opacity: u8,
    pub radius: f32,
}

#[derive(Debug, Error, PartialEq)]
pub enum AppearanceError {
    #[error("blur and opacity must be between 0 and 100")]
    InvalidPercentage,
    #[error("corner radius must be between 0 and 48")]
    InvalidRadius,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeKind::LiquidGlass,
            blur: 72,
            opacity: 78,
            radius: 24.0,
        }
    }
}

impl Appearance {
    pub fn validate(&self) -> Result<(), AppearanceError> {
        if self.blur > 100 || self.opacity > 100 {
            return Err(AppearanceError::InvalidPercentage);
        }
        if !(0.0..=48.0).contains(&self.radius) {
            return Err(AppearanceError::InvalidRadius);
        }
        Ok(())
    }

    pub fn effective_surface(&self) -> u32 {
        let base = self.theme.palette().surface;
        let alpha = ((u32::from(self.opacity) * 255) / 100).clamp(0, 255);
        (base & 0xffff_ff00) | alpha
    }
}

#[derive(Debug, Clone, Default)]
pub struct AppearanceHistory {
    current: Appearance,
    undo_stack: Vec<Appearance>,
}

impl AppearanceHistory {
    pub fn new(initial: Appearance) -> Self {
        Self {
            current: initial,
            undo_stack: Vec::new(),
        }
    }

    pub fn current(&self) -> &Appearance {
        &self.current
    }

    pub fn apply(&mut self, next: Appearance) -> Result<(), AppearanceError> {
        next.validate()?;
        self.undo_stack.push(self.current.clone());
        self.current = next;
        Ok(())
    }

    pub fn undo(&mut self) -> bool {
        if let Some(previous) = self.undo_stack.pop() {
            self.current = previous;
            true
        } else {
            false
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PillState {
    pub space: ExecutionSpace,
    pub mode: ControlMode,
    pub appearance: Appearance,
    pub draft: String,
    pub listening: bool,
    pub busy: bool,
}

impl Default for PillState {
    fn default() -> Self {
        Self {
            space: ExecutionSpace::Local,
            mode: ControlMode::Live,
            appearance: Appearance::default(),
            draft: String::new(),
            listening: false,
            busy: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_appearance_is_valid() {
        assert_eq!(Appearance::default().validate(), Ok(()));
    }

    #[test]
    fn every_theme_has_a_non_transparent_accent() {
        for theme in ThemeKind::ALL {
            assert_eq!(theme.palette().accent & 0xff, 0xff);
            assert!(!theme.label().is_empty());
        }
    }

    #[test]
    fn appearance_history_applies_and_undoes() {
        let mut history = AppearanceHistory::new(Appearance::default());
        let next = Appearance {
            theme: ThemeKind::Acrylic,
            opacity: 50,
            ..Default::default()
        };
        history.apply(next).unwrap();
        assert_eq!(history.current().theme, ThemeKind::Acrylic);
        assert_eq!(history.current().effective_surface() & 0xff, 127);
        assert!(history.undo());
        assert_eq!(history.current().theme, ThemeKind::LiquidGlass);
    }
}
