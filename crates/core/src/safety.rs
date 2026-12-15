use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::DesktopAction;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Routine,
    Confirm,
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyDecision {
    pub risk: RiskLevel,
    pub reason: &'static str,
}

#[derive(Debug, Clone)]
pub struct SafetyPolicy {
    pub allow_external_navigation: bool,
    pub allow_text_entry: bool,
}

impl Default for SafetyPolicy {
    fn default() -> Self {
        Self {
            allow_external_navigation: false,
            allow_text_entry: true,
        }
    }
}

impl SafetyPolicy {
    pub fn evaluate(&self, action: &DesktopAction) -> SafetyDecision {
        match action {
            DesktopAction::Open { .. } if !self.allow_external_navigation => SafetyDecision {
                risk: RiskLevel::Confirm,
                reason: "opening an external target requires confirmation",
            },
            DesktopAction::Type { .. } | DesktopAction::SetValue { .. }
                if !self.allow_text_entry =>
            {
                SafetyDecision {
                    risk: RiskLevel::Blocked,
                    reason: "text entry is disabled by policy",
                }
            }
            DesktopAction::Key { key, modifiers }
                if key.eq_ignore_ascii_case("delete")
                    && (contains(modifiers, "cmd") || contains(modifiers, "ctrl")) =>
            {
                SafetyDecision {
                    risk: RiskLevel::Confirm,
                    reason: "destructive key chord requires confirmation",
                }
            }
            _ => SafetyDecision {
                risk: RiskLevel::Routine,
                reason: "routine local action",
            },
        }
    }
}

fn contains(values: &[String], needle: &str) -> bool {
    values
        .iter()
        .any(|value| value.eq_ignore_ascii_case(needle))
}

#[derive(Debug, Clone)]
pub struct TakeoverTracker {
    events_ms: VecDeque<u64>,
    threshold: usize,
    window_ms: u64,
}

impl Default for TakeoverTracker {
    fn default() -> Self {
        Self::new(2, 20_000)
    }
}

impl TakeoverTracker {
    pub fn new(threshold: usize, window_ms: u64) -> Self {
        Self {
            events_ms: VecDeque::new(),
            threshold: threshold.max(1),
            window_ms: window_ms.max(1),
        }
    }

    pub fn record(&mut self, now_ms: u64) -> bool {
        self.events_ms.push_back(now_ms);
        while self
            .events_ms
            .front()
            .is_some_and(|event| now_ms.saturating_sub(*event) > self.window_ms)
        {
            self.events_ms.pop_front();
        }
        self.events_ms.len() >= self.threshold
    }

    pub fn clear(&mut self) {
        self.events_ms.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_navigation_requires_confirmation_by_default() {
        let action = DesktopAction::Open {
            target: "https://example.com".into(),
        };
        assert_eq!(
            SafetyPolicy::default().evaluate(&action).risk,
            RiskLevel::Confirm
        );
    }

    #[test]
    fn suggests_ghost_after_repeated_takeovers() {
        let mut tracker = TakeoverTracker::default();
        assert!(!tracker.record(1_000));
        assert!(tracker.record(15_000));
        tracker.clear();
        assert!(!tracker.record(30_000));
    }
}
