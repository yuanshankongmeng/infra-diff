// src/summary/service.rs
//
// ServiceExtractor: simple field-group-only extractor for Service objects.

use super::extract::{FieldGroup, FieldGroupMode, KindExtractor};

pub struct ServiceExtractor;

impl KindExtractor for ServiceExtractor {
    fn field_groups(&self) -> Vec<FieldGroup> {
        vec![
            FieldGroup {
                prefix: &["spec", "type"],
                label: "type",
                mode: FieldGroupMode::EachOp,
            },
            FieldGroup {
                prefix: &["spec", "ports"],
                label: "ports",
                mode: FieldGroupMode::Collapsed,
            },
            FieldGroup {
                prefix: &["spec", "selector"],
                label: "selector",
                mode: FieldGroupMode::Collapsed,
            },
        ]
    }
    // Uses default extract() — no override needed.
}
