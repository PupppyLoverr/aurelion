pub mod openui_lang;
pub mod providers;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub use openui_lang::{OpenUiParseError, parse_openui_lang};
pub use providers::{ComposioConfig, InstaBoxClient, OpenAiCompatibleConfig, ProviderError};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessProfile {
    pub name: String,
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub model: Option<String>,
    pub working_directory: Option<PathBuf>,
    pub environment: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarnessResponse {
    pub text: String,
    pub stderr: String,
}

#[derive(Debug, Error)]
pub enum HarnessError {
    #[error("harness name and program are required")]
    InvalidProfile,
    #[error("prompt cannot be empty")]
    EmptyPrompt,
    #[error("failed to launch harness: {0}")]
    Launch(#[from] std::io::Error),
    #[error("harness exited unsuccessfully: {0}")]
    Process(String),
}

impl HarnessProfile {
    pub fn run(&self, prompt: &str) -> Result<HarnessResponse, HarnessError> {
        if self.name.trim().is_empty() || self.program.as_os_str().is_empty() {
            return Err(HarnessError::InvalidProfile);
        }
        if prompt.trim().is_empty() {
            return Err(HarnessError::EmptyPrompt);
        }
        let mut command = Command::new(&self.program);
        command
            .args(self.arguments.iter().map(|argument| {
                if argument == "{prompt}" {
                    prompt
                } else {
                    argument
                }
            }))
            .envs(&self.environment)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(directory) = &self.working_directory {
            command.current_dir(directory);
        }
        let output = command.output()?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !output.status.success() {
            return Err(HarnessError::Process(if stderr.is_empty() {
                format!("exit status {}", output.status)
            } else {
                stderr
            }));
        }
        Ok(HarnessResponse {
            text: stdout,
            stderr,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OpenUiNode {
    Text {
        text: String,
    },
    Card {
        title: String,
        children: Vec<OpenUiNode>,
    },
    Form {
        id: String,
        fields: Vec<FormField>,
        submit_label: String,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Confirm {
        id: String,
        title: String,
        detail: String,
        confirm_label: String,
        destructive: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormField {
    pub id: String,
    pub label: String,
    pub kind: FormFieldKind,
    pub required: bool,
    pub value: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormFieldKind {
    Text,
    Multiline,
    Number,
    Toggle,
    Select,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OpenUiError {
    #[error("OpenUI tree exceeds 128 nodes")]
    TooManyNodes,
    #[error("interactive component id cannot be empty")]
    EmptyId,
    #[error("table rows must match the column count")]
    InvalidTable,
    #[error("visible labels cannot be empty")]
    EmptyLabel,
}

impl OpenUiNode {
    pub fn validate(&self) -> Result<(), OpenUiError> {
        let mut count = 0;
        self.validate_inner(&mut count)
    }

    fn validate_inner(&self, count: &mut usize) -> Result<(), OpenUiError> {
        *count += 1;
        if *count > 128 {
            return Err(OpenUiError::TooManyNodes);
        }
        match self {
            Self::Text { text } if text.trim().is_empty() => Err(OpenUiError::EmptyLabel),
            Self::Card { title, children } => {
                if title.trim().is_empty() {
                    return Err(OpenUiError::EmptyLabel);
                }
                for child in children {
                    child.validate_inner(count)?;
                }
                Ok(())
            }
            Self::Form {
                id,
                fields,
                submit_label,
            } => {
                if id.trim().is_empty() || fields.iter().any(|field| field.id.trim().is_empty()) {
                    return Err(OpenUiError::EmptyId);
                }
                if submit_label.trim().is_empty()
                    || fields.iter().any(|field| field.label.trim().is_empty())
                {
                    return Err(OpenUiError::EmptyLabel);
                }
                Ok(())
            }
            Self::Table { columns, rows } => {
                if columns.is_empty() || columns.iter().any(|column| column.trim().is_empty()) {
                    return Err(OpenUiError::EmptyLabel);
                }
                if rows.iter().any(|row| row.len() != columns.len()) {
                    return Err(OpenUiError::InvalidTable);
                }
                Ok(())
            }
            Self::Confirm {
                id,
                title,
                confirm_label,
                ..
            } => {
                if id.trim().is_empty() {
                    return Err(OpenUiError::EmptyId);
                }
                if title.trim().is_empty() || confirm_label.trim().is_empty() {
                    return Err(OpenUiError::EmptyLabel);
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_a_local_cli_harness() {
        let profile = HarnessProfile {
            name: "echo".into(),
            program: PathBuf::from("printf"),
            arguments: vec!["%s".into(), "{prompt}".into()],
            model: None,
            working_directory: None,
            environment: BTreeMap::new(),
        };
        assert_eq!(profile.run("hello").unwrap().text, "hello");
    }

    #[test]
    fn rejects_ragged_tables() {
        let node = OpenUiNode::Table {
            columns: vec!["A".into(), "B".into()],
            rows: vec![vec!["only one".into()]],
        };
        assert_eq!(node.validate(), Err(OpenUiError::InvalidTable));
    }
}
