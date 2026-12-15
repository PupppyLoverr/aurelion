pub mod browser;
pub mod capture;
pub mod ocr;

use std::collections::{BTreeMap, BTreeSet};

pub use browser::{BrowserError, BrowserTarget, list_cdp_targets};
pub use capture::{CaptureError, capture_frontmost};
pub use ocr::{OcrError, recognize_text_nodes};

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Application,
    Window,
    Group,
    Button,
    Link,
    Text,
    TextField,
    Checkbox,
    Radio,
    Slider,
    Menu,
    MenuItem,
    Tab,
    Table,
    Row,
    Cell,
    Image,
    Canvas,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SemanticAction {
    Press,
    Focus,
    SetValue,
    Increment,
    Decrement,
    Scroll,
    ShowMenu,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub role: Role,
    pub name: String,
    pub value: Option<String>,
    pub bounds: Option<Rect>,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub actions: BTreeSet<SemanticAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticSnapshot {
    pub revision: u64,
    pub application: String,
    pub window: String,
    pub nodes: Vec<SemanticNode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SemanticPatch {
    pub from_revision: u64,
    pub to_revision: u64,
    pub upserted: Vec<SemanticNode>,
    pub removed: Vec<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum GraphError {
    #[error("semantic node id cannot be empty")]
    EmptyId,
    #[error("duplicate semantic node id: {0}")]
    DuplicateId(String),
    #[error("node {node} references missing parent {parent}")]
    MissingParent { node: String, parent: String },
    #[error("patch revision does not match graph revision")]
    RevisionMismatch,
}

#[derive(Debug, Clone, Default)]
pub struct SemanticGraph {
    revision: u64,
    nodes: BTreeMap<String, SemanticNode>,
}

impl SemanticGraph {
    pub fn from_snapshot(snapshot: SemanticSnapshot) -> Result<Self, GraphError> {
        let mut nodes = BTreeMap::new();
        for node in snapshot.nodes {
            if node.id.trim().is_empty() {
                return Err(GraphError::EmptyId);
            }
            if nodes.contains_key(&node.id) {
                return Err(GraphError::DuplicateId(node.id));
            }
            nodes.insert(node.id.clone(), node);
        }
        validate_parents(&nodes)?;
        Ok(Self {
            revision: snapshot.revision,
            nodes,
        })
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn get(&self, id: &str) -> Option<&SemanticNode> {
        self.nodes.get(id)
    }

    pub fn searchable(&self) -> impl Iterator<Item = &SemanticNode> {
        self.nodes
            .values()
            .filter(|node| node.enabled && (!node.name.is_empty() || node.value.is_some()))
    }

    pub fn apply(&mut self, patch: SemanticPatch) -> Result<(), GraphError> {
        if patch.from_revision != self.revision || patch.to_revision <= patch.from_revision {
            return Err(GraphError::RevisionMismatch);
        }
        let mut next = self.nodes.clone();
        for id in patch.removed {
            next.remove(&id);
        }
        for node in patch.upserted {
            if node.id.trim().is_empty() {
                return Err(GraphError::EmptyId);
            }
            next.insert(node.id.clone(), node);
        }
        validate_parents(&next)?;
        self.nodes = next;
        self.revision = patch.to_revision;
        Ok(())
    }

    pub fn compact_text(&self, max_nodes: usize) -> String {
        self.searchable()
            .take(max_nodes)
            .map(|node| {
                let value = node
                    .value
                    .as_deref()
                    .filter(|value| !value.is_empty())
                    .map(|value| format!(" value={value:?}"))
                    .unwrap_or_default();
                format!("{} {:?} {:?}{value}", node.id, node.role, node.name)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn validate_parents(nodes: &BTreeMap<String, SemanticNode>) -> Result<(), GraphError> {
    for node in nodes.values() {
        if let Some(parent) = &node.parent_id
            && !nodes.contains_key(parent)
        {
            return Err(GraphError::MissingParent {
                node: node.id.clone(),
                parent: parent.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, parent_id: Option<&str>, role: Role, name: &str) -> SemanticNode {
        SemanticNode {
            id: id.into(),
            parent_id: parent_id.map(Into::into),
            role,
            name: name.into(),
            value: None,
            bounds: None,
            enabled: true,
            focused: false,
            selected: false,
            actions: BTreeSet::new(),
        }
    }

    #[test]
    fn applies_incremental_patch_atomically() {
        let snapshot = SemanticSnapshot {
            revision: 1,
            application: "Demo".into(),
            window: "Main".into(),
            nodes: vec![node("root", None, Role::Window, "Main")],
        };
        let mut graph = SemanticGraph::from_snapshot(snapshot).unwrap();
        graph
            .apply(SemanticPatch {
                from_revision: 1,
                to_revision: 2,
                upserted: vec![node("save", Some("root"), Role::Button, "Save")],
                removed: vec![],
            })
            .unwrap();
        assert_eq!(graph.revision(), 2);
        assert!(graph.compact_text(10).contains("save Button \"Save\""));
    }

    #[test]
    fn rejects_dangling_parents_without_mutating_graph() {
        let mut graph = SemanticGraph::default();
        let result = graph.apply(SemanticPatch {
            from_revision: 0,
            to_revision: 1,
            upserted: vec![node("save", Some("missing"), Role::Button, "Save")],
            removed: vec![],
        });
        assert!(matches!(result, Err(GraphError::MissingParent { .. })));
        assert_eq!(graph.revision(), 0);
    }
}
