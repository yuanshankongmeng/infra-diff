// src/diff.rs
//
// Recursive JSON diff engine for infra-diff.
// Compares two serde_json::Value trees and produces a list of atomic diff operations
// expressed as RFC 6901 JSON Pointer paths.

use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::fmt;

/// RFC 6901 JSON Pointer path built from segments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonPath(Vec<String>);

impl JsonPath {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    /// Returns a new path with the given segment appended.
    pub fn push(&self, segment: impl Into<String>) -> Self {
        let mut segs = self.0.clone();
        segs.push(segment.into());
        Self(segs)
    }

    /// Render as an RFC 6901 JSON Pointer string (e.g. "/seg1/seg2").
    /// Escapes `~` as `~0` and `/` as `~1` per the spec.
    pub fn to_pointer(&self) -> String {
        if self.0.is_empty() {
            return String::new();
        }
        let mut out = String::new();
        for seg in &self.0 {
            out.push('/');
            for ch in seg.chars() {
                match ch {
                    '~' => out.push_str("~0"),
                    '/' => out.push_str("~1"),
                    _ => out.push(ch),
                }
            }
        }
        out
    }

    pub fn segments(&self) -> &[String] {
        &self.0
    }
}

impl fmt::Display for JsonPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.to_pointer())
    }
}

/// Atomic diff operation.
#[derive(Debug, Clone, PartialEq)]
pub enum DiffOp {
    Add {
        path: JsonPath,
        value: JsonValue,
    },
    Remove {
        path: JsonPath,
        value: JsonValue,
    },
    Replace {
        path: JsonPath,
        old: JsonValue,
        new: JsonValue,
    },
}

impl DiffOp {
    pub fn path(&self) -> &JsonPath {
        match self {
            DiffOp::Add { path, .. } => path,
            DiffOp::Remove { path, .. } => path,
            DiffOp::Replace { path, .. } => path,
        }
    }
}

/// Configuration for the diff engine.
#[derive(Debug, Clone)]
pub struct DiffConfig {
    /// Field names to match array elements by (tried in order). Default: ["name"].
    pub array_match_keys: Vec<String>,
}

impl Default for DiffConfig {
    fn default() -> Self {
        Self {
            array_match_keys: vec!["name".to_string()],
        }
    }
}

/// Compare two JSON values, return list of diff operations.
pub fn diff(old: &JsonValue, new: &JsonValue, config: &DiffConfig) -> Vec<DiffOp> {
    let mut ops = Vec::new();
    diff_recursive(old, new, &JsonPath::new(), config, &mut ops);
    ops
}

fn diff_recursive(
    old: &JsonValue,
    new: &JsonValue,
    path: &JsonPath,
    config: &DiffConfig,
    ops: &mut Vec<DiffOp>,
) {
    if old == new {
        return;
    }

    match (old, new) {
        (JsonValue::Object(old_map), JsonValue::Object(new_map)) => {
            diff_objects(old_map, new_map, path, config, ops);
        }
        (JsonValue::Array(old_arr), JsonValue::Array(new_arr)) => {
            diff_arrays(old_arr, new_arr, path, config, ops);
        }
        _ => {
            ops.push(DiffOp::Replace {
                path: path.clone(),
                old: old.clone(),
                new: new.clone(),
            });
        }
    }
}

fn diff_objects(
    old_map: &serde_json::Map<String, JsonValue>,
    new_map: &serde_json::Map<String, JsonValue>,
    path: &JsonPath,
    config: &DiffConfig,
    ops: &mut Vec<DiffOp>,
) {
    // Collect all keys in sorted order for deterministic output.
    let mut all_keys: Vec<&String> = old_map.keys().chain(new_map.keys()).collect();
    all_keys.sort();
    all_keys.dedup();

    for key in all_keys {
        let child_path = path.push(key.as_str());
        match (old_map.get(key), new_map.get(key)) {
            (Some(old_val), Some(new_val)) => {
                diff_recursive(old_val, new_val, &child_path, config, ops);
            }
            (Some(old_val), None) => {
                ops.push(DiffOp::Remove {
                    path: child_path,
                    value: old_val.clone(),
                });
            }
            (None, Some(new_val)) => {
                ops.push(DiffOp::Add {
                    path: child_path,
                    value: new_val.clone(),
                });
            }
            (None, None) => unreachable!(),
        }
    }
}

/// Try to match array elements by a named key field.
/// Returns None if neither array has elements with that key field.
/// On success returns pairs of (old_index, new_index) for matched elements,
/// plus unmatched indices as (Some(i), None) or (None, Some(j)).
fn try_match_by_key(
    old_arr: &[JsonValue],
    new_arr: &[JsonValue],
    key_field: &str,
) -> Option<Vec<(Option<usize>, Option<usize>)>> {
    // Check if at least one side has elements with this key field.
    let old_has = old_arr
        .iter()
        .any(|v| v.get(key_field).and_then(|k| k.as_str()).is_some());
    let new_has = new_arr
        .iter()
        .any(|v| v.get(key_field).and_then(|k| k.as_str()).is_some());

    if !old_has && !new_has {
        return None;
    }

    // Build key -> index maps.
    let mut old_by_key: HashMap<&str, usize> = HashMap::new();
    for (i, v) in old_arr.iter().enumerate() {
        if let Some(k) = v.get(key_field).and_then(|k| k.as_str()) {
            old_by_key.insert(k, i);
        }
    }

    let mut new_by_key: HashMap<&str, usize> = HashMap::new();
    for (i, v) in new_arr.iter().enumerate() {
        if let Some(k) = v.get(key_field).and_then(|k| k.as_str()) {
            new_by_key.insert(k, i);
        }
    }

    let mut result = Vec::new();
    let mut matched_new: std::collections::HashSet<usize> = std::collections::HashSet::new();

    // Collect all key names in sorted order for deterministic output.
    let mut all_key_names: Vec<&str> = old_by_key
        .keys()
        .chain(new_by_key.keys())
        .copied()
        .collect();
    all_key_names.sort();
    all_key_names.dedup();

    for key_name in all_key_names {
        match (old_by_key.get(key_name), new_by_key.get(key_name)) {
            (Some(&oi), Some(&ni)) => {
                result.push((Some(oi), Some(ni)));
                matched_new.insert(ni);
            }
            (Some(&oi), None) => {
                result.push((Some(oi), None));
            }
            (None, Some(&ni)) => {
                result.push((None, Some(ni)));
                matched_new.insert(ni);
            }
            (None, None) => unreachable!(),
        }
    }

    // Elements without the key field: treat as unmatched.
    for (i, v) in old_arr.iter().enumerate() {
        if v.get(key_field).and_then(|k| k.as_str()).is_none() {
            result.push((Some(i), None));
        }
    }
    for (i, v) in new_arr.iter().enumerate() {
        if !matched_new.contains(&i) && v.get(key_field).and_then(|k| k.as_str()).is_none() {
            result.push((None, Some(i)));
        }
    }

    Some(result)
}

fn diff_arrays(
    old_arr: &[JsonValue],
    new_arr: &[JsonValue],
    path: &JsonPath,
    config: &DiffConfig,
    ops: &mut Vec<DiffOp>,
) {
    // Try name-based matching first.
    for key_field in &config.array_match_keys {
        if let Some(pairs) = try_match_by_key(old_arr, new_arr, key_field) {
            for pair in &pairs {
                match pair {
                    (Some(oi), Some(ni)) => {
                        // Use the key field value as the path segment for readability.
                        let oi_str = oi.to_string();
                        let key_val = old_arr[*oi]
                            .get(key_field)
                            .and_then(|v| v.as_str())
                            .unwrap_or(&oi_str);
                        let child_path = path.push(key_val);
                        diff_recursive(&old_arr[*oi], &new_arr[*ni], &child_path, config, ops);
                    }
                    (Some(oi), None) => {
                        let key_val = old_arr[*oi]
                            .get(key_field)
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| oi.to_string());
                        let child_path = path.push(&key_val);
                        ops.push(DiffOp::Remove {
                            path: child_path,
                            value: old_arr[*oi].clone(),
                        });
                    }
                    (None, Some(ni)) => {
                        let key_val = new_arr[*ni]
                            .get(key_field)
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| ni.to_string());
                        let child_path = path.push(&key_val);
                        ops.push(DiffOp::Add {
                            path: child_path,
                            value: new_arr[*ni].clone(),
                        });
                    }
                    (None, None) => unreachable!(),
                }
            }
            return;
        }
    }

    // Fallback: compare by index.
    diff_arrays_by_index(old_arr, new_arr, path, config, ops);
}

fn diff_arrays_by_index(
    old_arr: &[JsonValue],
    new_arr: &[JsonValue],
    path: &JsonPath,
    config: &DiffConfig,
    ops: &mut Vec<DiffOp>,
) {
    let min_len = old_arr.len().min(new_arr.len());

    for i in 0..min_len {
        let child_path = path.push(i.to_string());
        diff_recursive(&old_arr[i], &new_arr[i], &child_path, config, ops);
    }

    // Extra elements in old → removals.
    for i in min_len..old_arr.len() {
        let child_path = path.push(i.to_string());
        ops.push(DiffOp::Remove {
            path: child_path,
            value: old_arr[i].clone(),
        });
    }

    // Extra elements in new → additions.
    for i in min_len..new_arr.len() {
        let child_path = path.push(i.to_string());
        ops.push(DiffOp::Add {
            path: child_path,
            value: new_arr[i].clone(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---- JsonPath tests ----

    #[test]
    fn json_path_empty() {
        let p = JsonPath::new();
        assert_eq!(p.to_pointer(), "");
        assert!(p.segments().is_empty());
    }

    #[test]
    fn json_path_simple() {
        let p = JsonPath::new().push("spec").push("replicas");
        assert_eq!(p.to_pointer(), "/spec/replicas");
        assert_eq!(p.segments(), &["spec", "replicas"]);
    }

    #[test]
    fn json_path_rfc6901_escaping() {
        // ~ must be escaped as ~0, / as ~1
        let p = JsonPath::new().push("a/b").push("c~d");
        assert_eq!(p.to_pointer(), "/a~1b/c~0d");
    }

    #[test]
    fn json_path_display() {
        let p = JsonPath::new().push("metadata").push("labels");
        assert_eq!(format!("{}", p), "/metadata/labels");
    }

    // ---- Identical values ----

    #[test]
    fn identical_values_no_ops() {
        let v = json!({"a": 1, "b": [1, 2], "c": {"d": true}});
        let ops = diff(&v, &v, &DiffConfig::default());
        assert!(ops.is_empty());
    }

    // ---- Scalar replace ----

    #[test]
    fn scalar_replace() {
        let old = json!({"replicas": 3});
        let new = json!({"replicas": 5});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Replace { path, old, new } => {
                assert_eq!(path.to_pointer(), "/replicas");
                assert_eq!(*old, json!(3));
                assert_eq!(*new, json!(5));
            }
            _ => panic!("expected Replace"),
        }
    }

    // ---- Object key added/removed ----

    #[test]
    fn object_key_added() {
        let old = json!({"a": 1});
        let new = json!({"a": 1, "b": 2});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Add { path, value } => {
                assert_eq!(path.to_pointer(), "/b");
                assert_eq!(*value, json!(2));
            }
            _ => panic!("expected Add"),
        }
    }

    #[test]
    fn object_key_removed() {
        let old = json!({"a": 1, "b": 2});
        let new = json!({"a": 1});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Remove { path, value } => {
                assert_eq!(path.to_pointer(), "/b");
                assert_eq!(*value, json!(2));
            }
            _ => panic!("expected Remove"),
        }
    }

    // ---- Nested object changes ----

    #[test]
    fn nested_object_change() {
        let old = json!({"spec": {"replicas": 3, "selector": "app=foo"}});
        let new = json!({"spec": {"replicas": 5, "selector": "app=foo"}});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].path().to_pointer(), "/spec/replicas");
    }

    // ---- Type change ----

    #[test]
    fn type_change_string_to_number() {
        let old = json!({"port": "8080"});
        let new = json!({"port": 8080});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Replace { path, old, new } => {
                assert_eq!(path.to_pointer(), "/port");
                assert_eq!(*old, json!("8080"));
                assert_eq!(*new, json!(8080));
            }
            _ => panic!("expected Replace"),
        }
    }

    // ---- Array by index ----

    #[test]
    fn array_element_changed_by_index() {
        let old = json!({"items": [1, 2, 3]});
        let new = json!({"items": [1, 99, 3]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].path().to_pointer(), "/items/1");
    }

    #[test]
    fn array_element_added_by_index() {
        let old = json!({"items": [1, 2]});
        let new = json!({"items": [1, 2, 3]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Add { path, value } => {
                assert_eq!(path.to_pointer(), "/items/2");
                assert_eq!(*value, json!(3));
            }
            _ => panic!("expected Add"),
        }
    }

    #[test]
    fn array_element_removed_by_index() {
        let old = json!({"items": [1, 2, 3]});
        let new = json!({"items": [1, 2]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Remove { path, value } => {
                assert_eq!(path.to_pointer(), "/items/2");
                assert_eq!(*value, json!(3));
            }
            _ => panic!("expected Remove"),
        }
    }

    // ---- Array name-matching ----

    #[test]
    fn array_name_matching_reorder_no_diff() {
        let old = json!({"containers": [
            {"name": "nginx", "image": "nginx:1.19"},
            {"name": "sidecar", "image": "envoy:1.0"},
        ]});
        let new = json!({"containers": [
            {"name": "sidecar", "image": "envoy:1.0"},
            {"name": "nginx", "image": "nginx:1.19"},
        ]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert!(ops.is_empty(), "reordering named elements should produce no diff");
    }

    #[test]
    fn array_name_matching_image_change() {
        let old = json!({"containers": [
            {"name": "nginx", "image": "nginx:1.19"},
        ]});
        let new = json!({"containers": [
            {"name": "nginx", "image": "nginx:1.21"},
        ]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].path().to_pointer(), "/containers/nginx/image");
    }

    #[test]
    fn array_name_matching_container_added() {
        let old = json!({"containers": [
            {"name": "nginx", "image": "nginx:1.19"},
        ]});
        let new = json!({"containers": [
            {"name": "nginx", "image": "nginx:1.19"},
            {"name": "sidecar", "image": "envoy:1.0"},
        ]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Add { path, .. } => {
                assert_eq!(path.to_pointer(), "/containers/sidecar");
            }
            _ => panic!("expected Add"),
        }
    }

    #[test]
    fn array_name_matching_container_removed() {
        let old = json!({"containers": [
            {"name": "nginx", "image": "nginx:1.19"},
            {"name": "sidecar", "image": "envoy:1.0"},
        ]});
        let new = json!({"containers": [
            {"name": "nginx", "image": "nginx:1.19"},
        ]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        match &ops[0] {
            DiffOp::Remove { path, .. } => {
                assert_eq!(path.to_pointer(), "/containers/sidecar");
            }
            _ => panic!("expected Remove"),
        }
    }

    #[test]
    fn array_without_name_falls_back_to_index() {
        let old = json!({"args": ["--port=8080", "--debug"]});
        let new = json!({"args": ["--port=9090", "--debug"]});
        let ops = diff(&old, &new, &DiffConfig::default());
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].path().to_pointer(), "/args/0");
    }

    // ---- DiffOp::path helper ----

    #[test]
    fn diff_op_path_accessor() {
        let op = DiffOp::Add {
            path: JsonPath::new().push("x"),
            value: json!(1),
        };
        assert_eq!(op.path().to_pointer(), "/x");
    }
}
