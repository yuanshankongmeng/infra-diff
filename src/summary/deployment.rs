// src/summary/deployment.rs
//
// DeploymentExtractor: handles workload kinds (Deployment, StatefulSet, DaemonSet, Job, CronJob).
// Overrides extract() to add container-level summarization.

use crate::diff::DiffOp;

use super::extract::{FieldGroup, FieldGroupMode, KindExtractor};
use super::{describe_op_short, label_from_path, op_path, ops_with_prefix, path_starts_with, FieldChange};

pub struct DeploymentExtractor;

impl KindExtractor for DeploymentExtractor {
    fn field_groups(&self) -> Vec<FieldGroup> {
        vec![
            FieldGroup {
                prefix: &["spec", "replicas"],
                label: "replicas",
                mode: FieldGroupMode::EachOp,
            },
            FieldGroup {
                prefix: &["spec", "template", "spec", "serviceAccountName"],
                label: "serviceAccountName",
                mode: FieldGroupMode::EachOp,
            },
            FieldGroup {
                prefix: &["spec", "template", "spec", "nodeSelector"],
                label: "nodeSelector",
                mode: FieldGroupMode::Collapsed,
            },
            FieldGroup {
                prefix: &["spec", "template", "spec", "tolerations"],
                label: "tolerations",
                mode: FieldGroupMode::Collapsed,
            },
            FieldGroup {
                prefix: &["spec", "template", "spec", "affinity"],
                label: "affinity",
                mode: FieldGroupMode::Collapsed,
            },
            FieldGroup {
                prefix: &["spec", "strategy"],
                label: "strategy",
                mode: FieldGroupMode::Collapsed,
            },
            FieldGroup {
                prefix: &["spec", "updateStrategy"],
                label: "strategy",
                mode: FieldGroupMode::Collapsed,
            },
        ]
    }

    fn extract(&self, ops: &[DiffOp]) -> Vec<FieldChange> {
        let groups = self.field_groups();
        let mut changes = Vec::new();

        // 1. Process field_groups with standard logic.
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

        // 2. Container-level changes.
        let container_prefixes: &[(&str, &[&str])] = &[
            ("container", &["spec", "template", "spec", "containers"]),
            (
                "initContainer",
                &["spec", "template", "spec", "initContainers"],
            ),
        ];

        let container_fields = &[
            "image",
            "args",
            "command",
            "env",
            "envFrom",
            "resources",
            "securityContext",
            "ports",
            "volumeMounts",
        ];

        for &(container_type, prefix) in container_prefixes {
            let container_ops = ops_with_prefix(ops, prefix);
            if container_ops.is_empty() {
                continue;
            }

            let prefix_len = prefix.len();
            let mut seen_containers: std::collections::HashMap<String, Vec<&DiffOp>> =
                std::collections::HashMap::new();

            for op in &container_ops {
                let segs = op_path(op).segments();
                if segs.len() > prefix_len {
                    let container_name = &segs[prefix_len];
                    seen_containers
                        .entry(container_name.clone())
                        .or_default()
                        .push(op);
                } else {
                    changes.push(FieldChange {
                        label: format!("{}s", container_type),
                        description: describe_op_short(op),
                    });
                }
            }

            let mut sorted_containers: Vec<_> = seen_containers.into_iter().collect();
            sorted_containers.sort_by(|a, b| a.0.cmp(&b.0));

            for (cname, c_ops) in sorted_containers {
                let whole_container: Vec<_> = c_ops
                    .iter()
                    .filter(|op| op_path(op).segments().len() == prefix_len + 1)
                    .collect();

                if !whole_container.is_empty() {
                    for op in whole_container {
                        let action = match op {
                            DiffOp::Add { .. } => "added",
                            DiffOp::Remove { .. } => "removed",
                            DiffOp::Replace { .. } => "replaced",
                        };
                        changes.push(FieldChange {
                            label: format!("{}({})", container_type, cname),
                            description: action.to_string(),
                        });
                    }
                    continue;
                }

                let mut field_changes = Vec::new();
                for field in container_fields {
                    let field_prefix: Vec<&str> = prefix
                        .iter()
                        .copied()
                        .chain(std::iter::once(cname.as_str()))
                        .chain(std::iter::once(*field))
                        .collect();
                    let ops_owned = c_ops.iter().copied().cloned().collect::<Vec<_>>();
                    let field_ops = ops_with_prefix(&ops_owned, &field_prefix);
                    if !field_ops.is_empty() {
                        if field_ops.len() == 1 {
                            field_changes.push(FieldChange {
                                label: format!("{}({}).{}", container_type, cname, field),
                                description: describe_op_short(&field_ops[0]),
                            });
                        } else {
                            field_changes.push(FieldChange {
                                label: format!("{}({}).{}", container_type, cname, field),
                                description: format!("{} changes", field_ops.len()),
                            });
                        }
                    }
                }

                if field_changes.is_empty() {
                    changes.push(FieldChange {
                        label: format!("{}({})", container_type, cname),
                        description: format!("{} changes", c_ops.len()),
                    });
                } else {
                    changes.extend(field_changes);
                }
            }
        }

        // 3. Catch remaining: not matched by field_groups or container prefixes.
        let container_prefix_vecs: Vec<Vec<&str>> = container_prefixes
            .iter()
            .map(|(_, p)| p.to_vec())
            .collect();

        for op in ops {
            let segs = op_path(op).segments();
            let captured_by_group = groups
                .iter()
                .any(|g| path_starts_with(segs, g.prefix));
            let captured_by_container = container_prefix_vecs
                .iter()
                .any(|p| path_starts_with(segs, p));
            if !captured_by_group && !captured_by_container {
                changes.push(FieldChange {
                    label: label_from_path(op_path(op), 0),
                    description: describe_op_short(op),
                });
            }
        }

        changes
    }
}
