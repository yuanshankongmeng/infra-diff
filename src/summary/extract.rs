// src/summary/extract.rs
//
// KindExtractor trait and FieldGroup types for declarative per-kind summarization.

use crate::diff::DiffOp;

use super::{describe_op_short, label_from_path, op_path, ops_with_prefix, path_starts_with, FieldChange};

/// How a field group should be rendered in the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldGroupMode {
    /// Show each op with describe_op_short (scalars: replicas, type).
    EachOp,
    /// Single "changed" line (sub-trees: nodeSelector, tolerations).
    Collapsed,
}

/// A declarative mapping from a path prefix to a summary label.
pub struct FieldGroup {
    pub prefix: &'static [&'static str],
    pub label: &'static str,
    pub mode: FieldGroupMode,
}

/// Trait for per-kind extraction logic.
///
/// Simple kinds only need to implement `field_groups()` and get the default
/// `extract()` for free. Complex kinds (Deployment) can override `extract()`.
pub trait KindExtractor {
    /// Declare which path prefixes map to which labels.
    fn field_groups(&self) -> Vec<FieldGroup> {
        Vec::new()
    }

    /// Process ops into human-readable field changes.
    ///
    /// Default implementation: iterate field_groups(), emit per-mode entries,
    /// then catch remaining ops as generic changes.
    fn extract(&self, ops: &[DiffOp]) -> Vec<FieldChange> {
        let groups = self.field_groups();
        let mut changes = Vec::new();

        for group in &groups {
            let matched = ops_with_prefix(ops, group.prefix);
            if matched.is_empty() {
                continue;
            }
            match group.mode {
                FieldGroupMode::EachOp => {
                    for op in matched {
                        changes.push(FieldChange {
                            label: group.label.to_string(),
                            description: describe_op_short(op),
                        });
                    }
                }
                FieldGroupMode::Collapsed => {
                    changes.push(FieldChange {
                        label: group.label.to_string(),
                        description: "changed".to_string(),
                    });
                }
            }
        }

        // Catch remaining: any op not matched by any group prefix.
        for op in ops {
            let segs = op_path(op).segments();
            let captured = groups
                .iter()
                .any(|g| path_starts_with(segs, g.prefix));
            if !captured {
                changes.push(FieldChange {
                    label: label_from_path(op_path(op), 0),
                    description: describe_op_short(op),
                });
            }
        }

        changes
    }
}
