// src/summary/mod.rs
//
// Kind-specific summary extraction for infra-diff.
// Transforms raw DiffOp lists into human-readable change descriptions,
// dispatching on Kubernetes object kind.

mod deployment;
mod extract;
mod service;

use serde_json::Value as JsonValue;

use crate::diff::{DiffConfig, DiffOp, JsonPath, diff};
use crate::key::ObjectKey;
use crate::matching::MatchResult;

use deployment::DeploymentExtractor;
use extract::KindExtractor;
use service::ServiceExtractor;

/// One human-readable change line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub label: String,
    pub description: String,
}

/// Summary for one object.
#[derive(Debug, Clone)]
pub struct ObjectSummary {
    pub key: ObjectKey,
    pub changes: Vec<FieldChange>,
}

/// A modified object: raw ops + human summary.
#[derive(Debug, Clone)]
pub struct ObjectModified {
    pub key: ObjectKey,
    pub ops: Vec<DiffOp>,
    pub summary: ObjectSummary,
}

/// Complete diff report.
#[derive(Debug)]
pub struct DiffReport {
    pub added: Vec<ObjectKey>,
    pub removed: Vec<ObjectKey>,
    pub modified: Vec<ObjectModified>,
}

/// Build report from match result: diff each common object, skip unchanged.
pub fn build_report(match_result: &MatchResult, diff_config: &DiffConfig) -> DiffReport {
    let mut modified = Vec::new();

    for key in &match_result.common {
        let old = &match_result.old_map[key];
        let new = &match_result.new_map[key];
        let ops = diff(old, new, diff_config);

        if ops.is_empty() {
            continue;
        }

        let summary = summarize_object(key, &ops, old, new);
        modified.push(ObjectModified {
            key: key.clone(),
            ops,
            summary,
        });
    }

    DiffReport {
        added: match_result.added.clone(),
        removed: match_result.removed.clone(),
        modified,
    }
}

// ---------------------------------------------------------------------------
// Summarizer dispatch
// ---------------------------------------------------------------------------

fn summarize_object(
    key: &ObjectKey,
    ops: &[DiffOp],
    _old: &JsonValue,
    _new: &JsonValue,
) -> ObjectSummary {
    let changes = match key.kind.as_str() {
        "Deployment" | "StatefulSet" | "DaemonSet" | "Job" | "CronJob" => {
            DeploymentExtractor.extract(ops)
        }
        "Service" => ServiceExtractor.extract(ops),
        "Ingress" => summarize_ingress(ops),
        "ConfigMap" => summarize_configmap(ops),
        "Secret" => summarize_secret(ops),
        "Role" | "ClusterRole" => summarize_role(ops),
        "RoleBinding" | "ClusterRoleBinding" => summarize_rolebinding(ops),
        "PodDisruptionBudget" => summarize_pdb(ops),
        "HorizontalPodAutoscaler" => summarize_hpa(ops),
        _ => summarize_generic(ops),
    };

    ObjectSummary {
        key: key.clone(),
        changes,
    }
}

// ---------------------------------------------------------------------------
// Helpers (pub(crate) for use by extractors)
// ---------------------------------------------------------------------------

pub(crate) fn op_path(op: &DiffOp) -> &JsonPath {
    op.path()
}

pub(crate) fn path_starts_with(segments: &[String], prefix: &[&str]) -> bool {
    if segments.len() < prefix.len() {
        return false;
    }
    segments.iter().zip(prefix.iter()).all(|(a, b)| a == b)
}

/// Compact display for a JSON value: truncate strings >60 chars, show array counts.
pub(crate) fn format_value_short(v: &JsonValue) -> String {
    match v {
        JsonValue::String(s) => {
            if s.len() > 60 {
                format!("\"{}...\"", &s[..57])
            } else {
                format!("\"{}\"", s)
            }
        }
        JsonValue::Array(arr) => format!("[{} items]", arr.len()),
        JsonValue::Object(_) => "{...}".to_string(),
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => n.to_string(),
    }
}

pub(crate) fn describe_op_short(op: &DiffOp) -> String {
    match op {
        DiffOp::Add { value, .. } => format!("added {}", format_value_short(value)),
        DiffOp::Remove { value, .. } => format!("removed {}", format_value_short(value)),
        DiffOp::Replace { old, new, .. } => {
            format!("{} -> {}", format_value_short(old), format_value_short(new))
        }
    }
}

/// Collect ops whose path starts with the given prefix.
pub(crate) fn ops_with_prefix<'a>(ops: &'a [DiffOp], prefix: &[&str]) -> Vec<&'a DiffOp> {
    ops.iter()
        .filter(|op| path_starts_with(op_path(op).segments(), prefix))
        .collect()
}

/// Produce a label from a path, stripping a known prefix and joining the rest.
pub(crate) fn label_from_path(path: &JsonPath, strip_prefix_len: usize) -> String {
    let segs = path.segments();
    if segs.len() <= strip_prefix_len {
        return path.to_pointer();
    }
    segs[strip_prefix_len..].join(".")
}

// ---------------------------------------------------------------------------
// Unmigrated kind-specific summarizers (kept as-is for now)
// ---------------------------------------------------------------------------

fn summarize_ingress(ops: &[DiffOp]) -> Vec<FieldChange> {
    let mut changes = Vec::new();

    for op in ops_with_prefix(ops, &["spec", "ingressClassName"]) {
        changes.push(FieldChange {
            label: "ingressClassName".to_string(),
            description: describe_op_short(op),
        });
    }

    if !ops_with_prefix(ops, &["spec", "rules"]).is_empty() {
        changes.push(FieldChange {
            label: "rules".to_string(),
            description: "changed".to_string(),
        });
    }

    if !ops_with_prefix(ops, &["spec", "tls"]).is_empty() {
        changes.push(FieldChange {
            label: "tls".to_string(),
            description: "changed".to_string(),
        });
    }

    let captured = &[
        &["spec", "ingressClassName"] as &[&str],
        &["spec", "rules"],
        &["spec", "tls"],
    ];
    for op in ops {
        let segs = op_path(op).segments();
        if !captured.iter().any(|p| path_starts_with(segs, p)) {
            changes.push(FieldChange {
                label: label_from_path(op_path(op), 0),
                description: describe_op_short(op),
            });
        }
    }

    changes
}

fn summarize_configmap(ops: &[DiffOp]) -> Vec<FieldChange> {
    let mut changes = Vec::new();

    for op in ops_with_prefix(ops, &["data"]) {
        let segs = op_path(op).segments();
        let key_name = if segs.len() > 1 {
            segs[1].clone()
        } else {
            "data".to_string()
        };

        let action = match op {
            DiffOp::Add { .. } => "added",
            DiffOp::Remove { .. } => "removed",
            DiffOp::Replace { .. } => "changed",
        };

        changes.push(FieldChange {
            label: format!("data.{}", key_name),
            description: action.to_string(),
        });
    }

    // Catch non-data changes.
    for op in ops {
        if !path_starts_with(op_path(op).segments(), &["data"]) {
            changes.push(FieldChange {
                label: label_from_path(op_path(op), 0),
                description: describe_op_short(op),
            });
        }
    }

    changes
}

fn summarize_secret(ops: &[DiffOp]) -> Vec<FieldChange> {
    let mut changes = Vec::new();

    for op in ops_with_prefix(ops, &["data"]) {
        let segs = op_path(op).segments();
        let key_name = if segs.len() > 1 {
            segs[1].clone()
        } else {
            "data".to_string()
        };

        // Never show secret values.
        let action = match op {
            DiffOp::Add { .. } => "added",
            DiffOp::Remove { .. } => "removed",
            DiffOp::Replace { .. } => "changed",
        };

        changes.push(FieldChange {
            label: format!("data.{}", key_name),
            description: action.to_string(),
        });
    }

    for op in ops_with_prefix(ops, &["stringData"]) {
        let segs = op_path(op).segments();
        let key_name = if segs.len() > 1 {
            segs[1].clone()
        } else {
            "stringData".to_string()
        };

        let action = match op {
            DiffOp::Add { .. } => "added",
            DiffOp::Remove { .. } => "removed",
            DiffOp::Replace { .. } => "changed",
        };

        changes.push(FieldChange {
            label: format!("stringData.{}", key_name),
            description: action.to_string(),
        });
    }

    // Catch other changes (type, metadata, etc.) but not data/stringData.
    for op in ops {
        let segs = op_path(op).segments();
        if !path_starts_with(segs, &["data"]) && !path_starts_with(segs, &["stringData"]) {
            changes.push(FieldChange {
                label: label_from_path(op_path(op), 0),
                description: describe_op_short(op),
            });
        }
    }

    changes
}

fn summarize_role(ops: &[DiffOp]) -> Vec<FieldChange> {
    let mut changes = Vec::new();

    if !ops_with_prefix(ops, &["rules"]).is_empty() {
        changes.push(FieldChange {
            label: "rules".to_string(),
            description: "changed".to_string(),
        });
    }

    for op in ops {
        if !path_starts_with(op_path(op).segments(), &["rules"]) {
            changes.push(FieldChange {
                label: label_from_path(op_path(op), 0),
                description: describe_op_short(op),
            });
        }
    }

    changes
}

fn summarize_rolebinding(ops: &[DiffOp]) -> Vec<FieldChange> {
    let mut changes = Vec::new();

    if !ops_with_prefix(ops, &["subjects"]).is_empty() {
        changes.push(FieldChange {
            label: "subjects".to_string(),
            description: "changed".to_string(),
        });
    }

    if !ops_with_prefix(ops, &["roleRef"]).is_empty() {
        changes.push(FieldChange {
            label: "roleRef".to_string(),
            description: "changed".to_string(),
        });
    }

    let captured = &[&["subjects"] as &[&str], &["roleRef"]];
    for op in ops {
        let segs = op_path(op).segments();
        if !captured.iter().any(|p| path_starts_with(segs, p)) {
            changes.push(FieldChange {
                label: label_from_path(op_path(op), 0),
                description: describe_op_short(op),
            });
        }
    }

    changes
}

fn summarize_pdb(ops: &[DiffOp]) -> Vec<FieldChange> {
    let mut changes = Vec::new();

    for op in ops_with_prefix(ops, &["spec", "minAvailable"]) {
        changes.push(FieldChange {
            label: "minAvailable".to_string(),
            description: describe_op_short(op),
        });
    }

    for op in ops_with_prefix(ops, &["spec", "maxUnavailable"]) {
        changes.push(FieldChange {
            label: "maxUnavailable".to_string(),
            description: describe_op_short(op),
        });
    }

    let captured = &[
        &["spec", "minAvailable"] as &[&str],
        &["spec", "maxUnavailable"],
    ];
    for op in ops {
        let segs = op_path(op).segments();
        if !captured.iter().any(|p| path_starts_with(segs, p)) {
            changes.push(FieldChange {
                label: label_from_path(op_path(op), 0),
                description: describe_op_short(op),
            });
        }
    }

    changes
}

fn summarize_hpa(ops: &[DiffOp]) -> Vec<FieldChange> {
    let mut changes = Vec::new();

    for op in ops_with_prefix(ops, &["spec", "minReplicas"]) {
        changes.push(FieldChange {
            label: "minReplicas".to_string(),
            description: describe_op_short(op),
        });
    }

    for op in ops_with_prefix(ops, &["spec", "maxReplicas"]) {
        changes.push(FieldChange {
            label: "maxReplicas".to_string(),
            description: describe_op_short(op),
        });
    }

    if !ops_with_prefix(ops, &["spec", "metrics"]).is_empty() {
        changes.push(FieldChange {
            label: "metrics".to_string(),
            description: "changed".to_string(),
        });
    }

    let captured = &[
        &["spec", "minReplicas"] as &[&str],
        &["spec", "maxReplicas"],
        &["spec", "metrics"],
    ];
    for op in ops {
        let segs = op_path(op).segments();
        if !captured.iter().any(|p| path_starts_with(segs, p)) {
            changes.push(FieldChange {
                label: label_from_path(op_path(op), 0),
                description: describe_op_short(op),
            });
        }
    }

    changes
}

fn summarize_generic(ops: &[DiffOp]) -> Vec<FieldChange> {
    ops.iter()
        .map(|op| FieldChange {
            label: label_from_path(op_path(op), 0),
            description: describe_op_short(op),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn make_key(kind: &str, name: &str) -> ObjectKey {
        ObjectKey::new("apps/v1", kind, "default", name)
    }

    fn default_config() -> DiffConfig {
        DiffConfig::default()
    }

    // ---- Workload: image change ----

    #[test]
    fn workload_image_change() {
        let old = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "web", "namespace": "default"},
            "spec": {
                "replicas": 3,
                "template": {"spec": {"containers": [
                    {"name": "nginx", "image": "nginx:1.19"}
                ]}}
            }
        });
        let new = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "web", "namespace": "default"},
            "spec": {
                "replicas": 3,
                "template": {"spec": {"containers": [
                    {"name": "nginx", "image": "nginx:1.21"}
                ]}}
            }
        });

        let ops = diff(&old, &new, &default_config());
        let key = make_key("Deployment", "web");
        let summary = summarize_object(&key, &ops, &old, &new);

        assert!(!summary.changes.is_empty());
        let image_change = summary.changes.iter().find(|c| c.label.contains("image"));
        assert!(image_change.is_some(), "should have image change");
        assert!(
            image_change.unwrap().description.contains("1.19"),
            "should mention old image"
        );
        assert!(
            image_change.unwrap().description.contains("1.21"),
            "should mention new image"
        );
    }

    // ---- Workload: replicas change ----

    #[test]
    fn workload_replicas_change() {
        let old = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "web", "namespace": "default"},
            "spec": {"replicas": 3}
        });
        let new = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "web", "namespace": "default"},
            "spec": {"replicas": 5}
        });

        let ops = diff(&old, &new, &default_config());
        let key = make_key("Deployment", "web");
        let summary = summarize_object(&key, &ops, &old, &new);

        let replicas_change = summary.changes.iter().find(|c| c.label == "replicas");
        assert!(replicas_change.is_some());
        assert!(replicas_change.unwrap().description.contains("3"));
        assert!(replicas_change.unwrap().description.contains("5"));
    }

    // ---- Workload: multiple container changes ----

    #[test]
    fn workload_multiple_container_changes() {
        let old = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "web", "namespace": "default"},
            "spec": {"template": {"spec": {"containers": [
                {"name": "nginx", "image": "nginx:1.19"},
                {"name": "sidecar", "image": "envoy:1.0"},
            ]}}}
        });
        let new = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "web", "namespace": "default"},
            "spec": {"template": {"spec": {"containers": [
                {"name": "nginx", "image": "nginx:1.21"},
                {"name": "sidecar", "image": "envoy:1.2"},
            ]}}}
        });

        let ops = diff(&old, &new, &default_config());
        let key = make_key("Deployment", "web");
        let summary = summarize_object(&key, &ops, &old, &new);

        let nginx = summary.changes.iter().find(|c| c.label.contains("nginx"));
        let sidecar = summary.changes.iter().find(|c| c.label.contains("sidecar"));

        assert!(nginx.is_some(), "should have nginx change");
        assert!(sidecar.is_some(), "should have sidecar change");
    }

    // ---- ConfigMap: key added/removed/changed ----

    #[test]
    fn configmap_key_changes() {
        let old = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": {"name": "cfg", "namespace": "default"},
            "data": {
                "config.yaml": "old-content",
                "removed-key": "value"
            }
        });
        let new = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": {"name": "cfg", "namespace": "default"},
            "data": {
                "config.yaml": "new-content",
                "added-key": "new-value"
            }
        });

        let ops = diff(&old, &new, &default_config());
        let key = ObjectKey::new("v1", "ConfigMap", "default", "cfg");
        let summary = summarize_object(&key, &ops, &old, &new);

        let labels: Vec<&str> = summary.changes.iter().map(|c| c.label.as_str()).collect();
        assert!(
            labels.contains(&"data.config.yaml"),
            "should have changed key"
        );
        assert!(labels.contains(&"data.added-key"), "should have added key");
        assert!(
            labels.contains(&"data.removed-key"),
            "should have removed key"
        );

        let changed = summary
            .changes
            .iter()
            .find(|c| c.label == "data.config.yaml")
            .unwrap();
        assert_eq!(changed.description, "changed");

        let added = summary
            .changes
            .iter()
            .find(|c| c.label == "data.added-key")
            .unwrap();
        assert_eq!(added.description, "added");

        let removed = summary
            .changes
            .iter()
            .find(|c| c.label == "data.removed-key")
            .unwrap();
        assert_eq!(removed.description, "removed");
    }

    // ---- Secret: values never appear in output ----

    #[test]
    fn secret_values_never_shown() {
        let old = json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": {"name": "mysecret", "namespace": "default"},
            "data": {
                "password": "c2VjcmV0MQ==",
                "removed": "b2xk"
            }
        });
        let new = json!({
            "apiVersion": "v1",
            "kind": "Secret",
            "metadata": {"name": "mysecret", "namespace": "default"},
            "data": {
                "password": "bmV3c2VjcmV0",
                "added": "bmV3"
            }
        });

        let ops = diff(&old, &new, &default_config());
        let key = ObjectKey::new("v1", "Secret", "default", "mysecret");
        let summary = summarize_object(&key, &ops, &old, &new);

        // Descriptions should only be "added", "removed", "changed" — no values.
        for change in &summary.changes {
            if change.label.starts_with("data.") {
                assert!(
                    ["added", "removed", "changed"].contains(&change.description.as_str()),
                    "secret value leaked in description: {} = {}",
                    change.label,
                    change.description
                );
            }
        }
    }

    // ---- Service: type change ----

    #[test]
    fn service_type_change() {
        let old = json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": {"name": "svc", "namespace": "default"},
            "spec": {"type": "ClusterIP", "ports": [{"port": 80}]}
        });
        let new = json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": {"name": "svc", "namespace": "default"},
            "spec": {"type": "LoadBalancer", "ports": [{"port": 80}]}
        });

        let ops = diff(&old, &new, &default_config());
        let key = ObjectKey::new("v1", "Service", "default", "svc");
        let summary = summarize_object(&key, &ops, &old, &new);

        let type_change = summary.changes.iter().find(|c| c.label == "type");
        assert!(type_change.is_some());
        assert!(type_change.unwrap().description.contains("ClusterIP"));
        assert!(type_change.unwrap().description.contains("LoadBalancer"));
    }

    // ---- Generic fallback ----

    #[test]
    fn generic_fallback_for_unknown_kind() {
        let old = json!({
            "apiVersion": "custom.io/v1",
            "kind": "MyResource",
            "metadata": {"name": "foo", "namespace": "default"},
            "spec": {"field": "old"}
        });
        let new = json!({
            "apiVersion": "custom.io/v1",
            "kind": "MyResource",
            "metadata": {"name": "foo", "namespace": "default"},
            "spec": {"field": "new"}
        });

        let ops = diff(&old, &new, &default_config());
        let key = ObjectKey::new("custom.io/v1", "MyResource", "default", "foo");
        let summary = summarize_object(&key, &ops, &old, &new);

        assert!(!summary.changes.is_empty());
    }

    // ---- build_report: unchanged common objects excluded ----

    #[test]
    fn build_report_excludes_unchanged() {
        let mut old_map = std::collections::HashMap::new();
        let mut new_map = std::collections::HashMap::new();

        let key_changed = ObjectKey::new("apps/v1", "Deployment", "default", "changed");
        let key_same = ObjectKey::new("v1", "ConfigMap", "default", "same");

        let deploy_old = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "changed", "namespace": "default"},
            "spec": {"replicas": 3}
        });
        let deploy_new = json!({
            "apiVersion": "apps/v1",
            "kind": "Deployment",
            "metadata": {"name": "changed", "namespace": "default"},
            "spec": {"replicas": 5}
        });
        let cm = json!({
            "apiVersion": "v1",
            "kind": "ConfigMap",
            "metadata": {"name": "same", "namespace": "default"},
            "data": {"key": "value"}
        });

        old_map.insert(key_changed.clone(), deploy_old);
        old_map.insert(key_same.clone(), cm.clone());
        new_map.insert(key_changed.clone(), deploy_new);
        new_map.insert(key_same.clone(), cm);

        let match_result = MatchResult {
            old_map,
            new_map,
            added: vec![],
            removed: vec![],
            common: vec![key_changed.clone(), key_same],
        };

        let report = build_report(&match_result, &default_config());

        assert_eq!(
            report.modified.len(),
            1,
            "only the changed object should appear"
        );
        assert_eq!(report.modified[0].key, key_changed);
    }
}
