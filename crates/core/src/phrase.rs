#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhraseDecision {
    Continue,
    SpeculativeOpen(String),
    Submit(String),
}

#[derive(Debug, Default)]
pub struct PhraseWindow {
    text: String,
    last_change_ms: u64,
    last_sound_ms: u64,
    speculative_opened: bool,
}

impl PhraseWindow {
    pub fn update(&mut self, text: impl Into<String>, now_ms: u64) -> PhraseDecision {
        let text = text.into();
        if self.text != text {
            self.text = text;
            self.last_change_ms = now_ms;
        }
        self.last_sound_ms = now_ms;

        if !self.speculative_opened
            && let Some(app) = speculative_app(&self.text)
        {
            self.speculative_opened = true;
            return PhraseDecision::SpeculativeOpen(app);
        }
        PhraseDecision::Continue
    }

    pub fn tick(&mut self, now_ms: u64) -> PhraseDecision {
        if self.text.trim().is_empty() {
            return PhraseDecision::Continue;
        }

        let stable_for = now_ms.saturating_sub(self.last_change_ms);
        let quiet_for = now_ms.saturating_sub(self.last_sound_ms);
        let tail = self
            .text
            .split_whitespace()
            .last()
            .unwrap_or_default()
            .trim_matches(|character: char| character.is_ascii_punctuation())
            .to_ascii_lowercase();
        let unfinished = [
            "and", "then", "for", "to", "the", "click", "open", "search", "with",
        ]
        .contains(&tail.as_str());
        let required = if unfinished { 900 } else { 450 };

        if stable_for >= required && quiet_for >= required {
            let result = std::mem::take(&mut self.text);
            self.speculative_opened = false;
            PhraseDecision::Submit(result)
        } else {
            PhraseDecision::Continue
        }
    }
}

fn speculative_app(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let words: Vec<_> = lower.split_whitespace().collect();
    if words
        .first()
        .is_none_or(|word| !["open", "launch"].contains(word))
    {
        return None;
    }
    let split = words.iter().position(|word| *word == "and")?;
    if !(2..=5).contains(&split) {
        return None;
    }
    Some(words[1..split].join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_app_before_full_phrase_finishes() {
        let mut window = PhraseWindow::default();
        assert_eq!(
            window.update("open chrome and search for rust", 100),
            PhraseDecision::SpeculativeOpen("chrome".into())
        );
    }

    #[test]
    fn submits_after_silence() {
        let mut window = PhraseWindow::default();
        window.update("open notes", 100);
        assert_eq!(
            window.tick(551),
            PhraseDecision::Submit("open notes".into())
        );
    }
}
