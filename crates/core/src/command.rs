use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandKind {
    Swarm,
    MegaCook,
    UltraSweep,
    Teach,
    Ghost,
    Live,
    Record,
    Research,
    Ship,
    Focus,
    Vm,
    Cloud,
    Status,
    Pause,
    Resume,
    Stop,
    Undo,
    Model,
    Space,
    Memory,
    Voice,
    Ui,
    Clip,
    Reset,
    Help,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextRef(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Command {
    pub kind: Option<CommandKind>,
    pub targets: Vec<Target>,
    pub contexts: Vec<ContextRef>,
    pub prompt: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ParseError {
    #[error("unknown command: /{0}")]
    UnknownCommand(String),
    #[error("command input is empty")]
    Empty,
}

impl Command {
    pub fn parse(input: &str) -> Result<Self, ParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(ParseError::Empty);
        }

        let mut kind = None;
        let mut targets = Vec::new();
        let mut contexts = Vec::new();
        let mut prompt = Vec::new();

        for (index, token) in trimmed.split_whitespace().enumerate() {
            if index == 0 && token.starts_with('/') {
                kind = Some(parse_kind(token.trim_start_matches('/'))?);
            } else if let Some(target) = token.strip_prefix('@') {
                if !target.is_empty() {
                    targets.push(Target(clean_suffix(target)));
                }
            } else if let Some(context) = token.strip_prefix('#') {
                if !context.is_empty() {
                    contexts.push(ContextRef(clean_suffix(context)));
                }
            } else {
                prompt.push(token);
            }
        }

        Ok(Self {
            kind,
            targets,
            contexts,
            prompt: prompt.join(" "),
        })
    }
}

fn clean_suffix(value: &str) -> String {
    value
        .trim_end_matches([',', '.', ':', ';'])
        .to_ascii_lowercase()
}

fn parse_kind(value: &str) -> Result<CommandKind, ParseError> {
    let kind = match value.to_ascii_lowercase().as_str() {
        "swarm" => CommandKind::Swarm,
        "megacook" => CommandKind::MegaCook,
        "ultrasweep" => CommandKind::UltraSweep,
        "teach" => CommandKind::Teach,
        "ghost" => CommandKind::Ghost,
        "live" => CommandKind::Live,
        "record" => CommandKind::Record,
        "research" => CommandKind::Research,
        "ship" => CommandKind::Ship,
        "focus" => CommandKind::Focus,
        "vm" => CommandKind::Vm,
        "cloud" => CommandKind::Cloud,
        "status" => CommandKind::Status,
        "pause" => CommandKind::Pause,
        "resume" => CommandKind::Resume,
        "stop" => CommandKind::Stop,
        "undo" => CommandKind::Undo,
        "model" => CommandKind::Model,
        "space" => CommandKind::Space,
        "memory" => CommandKind::Memory,
        "voice" => CommandKind::Voice,
        "ui" => CommandKind::Ui,
        "clip" => CommandKind::Clip,
        "reset" => CommandKind::Reset,
        "help" => CommandKind::Help,
        other => return Err(ParseError::UnknownCommand(other.to_string())),
    };
    Ok(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_command_targets_and_contexts() {
        let command =
            Command::parse("/swarm @nova research pricing from #tab and @atlas update #notion")
                .unwrap();
        assert_eq!(command.kind, Some(CommandKind::Swarm));
        assert_eq!(
            command.targets,
            vec![Target("nova".into()), Target("atlas".into())]
        );
        assert_eq!(
            command.contexts,
            vec![ContextRef("tab".into()), ContextRef("notion".into())]
        );
        assert_eq!(command.prompt, "research pricing from and update");
    }

    #[test]
    fn accepts_natural_prompt_without_slash_command() {
        let command = Command::parse("open notes @atlas #window").unwrap();
        assert_eq!(command.kind, None);
        assert_eq!(command.prompt, "open notes");
    }
}
