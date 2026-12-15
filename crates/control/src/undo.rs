use aurelion_core::DesktopAction;
use aurelion_semantic::SemanticGraph;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoEntry {
    pub description: String,
    pub reverse_action: DesktopAction,
}

#[derive(Debug, Clone, Default)]
pub struct ActionUndoLog {
    entries: Vec<UndoEntry>,
}

impl ActionUndoLog {
    pub fn record(&mut self, action: &DesktopAction, graph: &SemanticGraph) {
        match action {
            DesktopAction::SetValue { element_id, .. } => {
                if let Some(node) = graph.get(element_id) {
                    self.entries.push(UndoEntry {
                        description: format!("Restore value of {}", node.name),
                        reverse_action: DesktopAction::SetValue {
                            element_id: element_id.clone(),
                            value: node.value.clone().unwrap_or_default(),
                        },
                    });
                }
            }
            DesktopAction::Type { text } if !text.is_empty() => {
                let modifier = if cfg!(target_os = "macos") {
                    "cmd"
                } else {
                    "ctrl"
                };
                self.entries.push(UndoEntry {
                    description: format!("Undo typing ({} chars)", text.len()),
                    reverse_action: DesktopAction::Key {
                        key: "z".into(),
                        modifiers: vec![modifier.into()],
                    },
                });
            }
            DesktopAction::Scroll { x, y, delta } => {
                self.entries.push(UndoEntry {
                    description: "Reverse scroll".into(),
                    reverse_action: DesktopAction::Scroll {
                        x: *x,
                        y: *y,
                        delta: -*delta,
                    },
                });
            }
            _ => {}
        }
    }

    pub fn pop_undo(&mut self) -> Option<UndoEntry> {
        self.entries.pop()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurelion_semantic::{Role, SemanticNode, SemanticSnapshot};
    use std::collections::BTreeSet;

    #[test]
    fn records_and_reverses_set_value_and_scroll() {
        let graph = SemanticGraph::from_snapshot(SemanticSnapshot {
            revision: 1,
            application: "Notes".into(),
            window: "Draft".into(),
            nodes: vec![
                SemanticNode {
                    id: "w0".into(),
                    parent_id: None,
                    role: Role::Window,
                    name: "Draft".into(),
                    value: None,
                    bounds: None,
                    enabled: true,
                    focused: true,
                    selected: false,
                    actions: BTreeSet::new(),
                },
                SemanticNode {
                    id: "e1".into(),
                    parent_id: Some("w0".into()),
                    role: Role::TextField,
                    name: "Title".into(),
                    value: Some("Original".into()),
                    bounds: None,
                    enabled: true,
                    focused: false,
                    selected: false,
                    actions: BTreeSet::new(),
                },
            ],
        })
        .unwrap();

        let mut log = ActionUndoLog::default();
        log.record(
            &DesktopAction::SetValue {
                element_id: "e1".into(),
                value: "Updated".into(),
            },
            &graph,
        );
        log.record(
            &DesktopAction::Scroll {
                x: 100,
                y: 100,
                delta: 240,
            },
            &graph,
        );
        assert_eq!(log.len(), 2);

        let scroll_undo = log.pop_undo().unwrap();
        assert_eq!(
            scroll_undo.reverse_action,
            DesktopAction::Scroll {
                x: 100,
                y: 100,
                delta: -240,
            }
        );

        let value_undo = log.pop_undo().unwrap();
        assert_eq!(
            value_undo.reverse_action,
            DesktopAction::SetValue {
                element_id: "e1".into(),
                value: "Original".into(),
            }
        );
    }
}
