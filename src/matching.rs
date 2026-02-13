// src/matching.rs
//
// Object matching for infra-diff.
// Matches Kubernetes objects between old and new manifest sets by ObjectKey.
// Produces three categories: added, removed, and common (potentially modified).

use std::collections::{HashMap, HashSet};

use color_eyre::eyre::Result;
use serde_json::Value as JsonValue;

use crate::key::{extract_object_key, ObjectKey};
use crate::load::LoadedDoc;

pub struct MatchResult {
    pub old_map: HashMap<ObjectKey, JsonValue>,
    pub new_map: HashMap<ObjectKey, JsonValue>,
    pub added: Vec<ObjectKey>,
    pub removed: Vec<ObjectKey>,
    pub common: Vec<ObjectKey>,
}

/// Build a map from ObjectKey -> JsonValue for a slice of loaded docs.
/// If duplicate keys exist, the later document wins (overwrites).
fn build_map(docs: &[LoadedDoc]) -> Result<HashMap<ObjectKey, JsonValue>> {
    let mut map = HashMap::new();
    for doc in docs {
        let key = extract_object_key(&doc.value)?;
        map.insert(key, doc.value.clone());
    }
    Ok(map)
}

/// Match objects between old and new document sets by their ObjectKey identity.
///
/// Returns a `MatchResult` containing:
/// - `old_map` / `new_map`: the keyed representations
/// - `added`: keys present only in new (sorted)
/// - `removed`: keys present only in old (sorted)
/// - `common`: keys present in both (sorted)
pub fn match_objects(old_docs: &[LoadedDoc], new_docs: &[LoadedDoc]) -> Result<MatchResult> {
    let old_map = build_map(old_docs)?;
    let new_map = build_map(new_docs)?;

    let old_keys: HashSet<&ObjectKey> = old_map.keys().collect();
    let new_keys: HashSet<&ObjectKey> = new_map.keys().collect();

    let mut added: Vec<ObjectKey> = new_keys.difference(&old_keys).map(|k| (*k).clone()).collect();
    let mut removed: Vec<ObjectKey> = old_keys.difference(&new_keys).map(|k| (*k).clone()).collect();
    let mut common: Vec<ObjectKey> = old_keys.intersection(&new_keys).map(|k| (*k).clone()).collect();

    added.sort();
    removed.sort();
    common.sort();

    Ok(MatchResult {
        old_map,
        new_map,
        added,
        removed,
        common,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    fn make_doc(api_version: &str, kind: &str, namespace: &str, name: &str) -> LoadedDoc {
        let mut metadata = serde_json::Map::new();
        metadata.insert("name".to_string(), json!(name));
        if !namespace.is_empty() {
            metadata.insert("namespace".to_string(), json!(namespace));
        }

        LoadedDoc {
            source: PathBuf::from("test.yaml"),
            doc_index: 0,
            value: json!({
                "apiVersion": api_version,
                "kind": kind,
                "metadata": metadata,
            }),
        }
    }

    #[test]
    fn test_empty_inputs() {
        let result = match_objects(&[], &[]).unwrap();
        assert!(result.added.is_empty());
        assert!(result.removed.is_empty());
        assert!(result.common.is_empty());
    }

    #[test]
    fn test_added_only() {
        let new_docs = vec![
            make_doc("v1", "ConfigMap", "default", "cfg-a"),
            make_doc("v1", "Service", "default", "svc-b"),
        ];

        let result = match_objects(&[], &new_docs).unwrap();

        assert_eq!(result.added.len(), 2);
        assert!(result.removed.is_empty());
        assert!(result.common.is_empty());
    }

    #[test]
    fn test_removed_only() {
        let old_docs = vec![
            make_doc("v1", "ConfigMap", "default", "cfg-a"),
            make_doc("v1", "Service", "default", "svc-b"),
        ];

        let result = match_objects(&old_docs, &[]).unwrap();

        assert!(result.added.is_empty());
        assert_eq!(result.removed.len(), 2);
        assert!(result.common.is_empty());
    }

    #[test]
    fn test_common_only() {
        let docs = vec![
            make_doc("v1", "ConfigMap", "default", "cfg-a"),
            make_doc("v1", "Service", "default", "svc-b"),
        ];

        let result = match_objects(&docs, &docs).unwrap();

        assert!(result.added.is_empty());
        assert!(result.removed.is_empty());
        assert_eq!(result.common.len(), 2);
    }

    #[test]
    fn test_mixed() {
        let old_docs = vec![
            make_doc("v1", "ConfigMap", "default", "cfg-a"),     // common
            make_doc("v1", "Service", "default", "svc-removed"), // removed
        ];
        let new_docs = vec![
            make_doc("v1", "ConfigMap", "default", "cfg-a"),   // common
            make_doc("v1", "Service", "default", "svc-added"), // added
        ];

        let result = match_objects(&old_docs, &new_docs).unwrap();

        assert_eq!(result.added.len(), 1);
        assert_eq!(result.added[0].name, "svc-added");

        assert_eq!(result.removed.len(), 1);
        assert_eq!(result.removed[0].name, "svc-removed");

        assert_eq!(result.common.len(), 1);
        assert_eq!(result.common[0].name, "cfg-a");
    }

    #[test]
    fn test_duplicate_keys_last_wins() {
        let docs = vec![
            LoadedDoc {
                source: PathBuf::from("test.yaml"),
                doc_index: 0,
                value: json!({
                    "apiVersion": "v1",
                    "kind": "ConfigMap",
                    "metadata": { "name": "cfg", "namespace": "default" },
                    "data": { "key": "first" },
                }),
            },
            LoadedDoc {
                source: PathBuf::from("test.yaml"),
                doc_index: 1,
                value: json!({
                    "apiVersion": "v1",
                    "kind": "ConfigMap",
                    "metadata": { "name": "cfg", "namespace": "default" },
                    "data": { "key": "second" },
                }),
            },
        ];

        let result = match_objects(&[], &docs).unwrap();

        assert_eq!(result.added.len(), 1);
        let val = &result.new_map[&result.added[0]];
        assert_eq!(val["data"]["key"], "second");
    }

    #[test]
    fn test_sorted_output() {
        let new_docs = vec![
            make_doc("v1", "Service", "default", "z-svc"),
            make_doc("v1", "ConfigMap", "default", "a-cfg"),
            make_doc("v1", "Deployment", "default", "m-deploy"),
        ];

        let result = match_objects(&[], &new_docs).unwrap();

        let names: Vec<&str> = result.added.iter().map(|k| k.name.as_str()).collect();
        // Sorted by sort_key: apiVersion|kind|namespace|name
        // v1|ConfigMap|default|a-cfg < v1|Deployment|default|m-deploy < v1|Service|default|z-svc
        assert_eq!(names, vec!["a-cfg", "m-deploy", "z-svc"]);
    }

    #[test]
    fn test_extract_failure() {
        let bad_doc = LoadedDoc {
            source: PathBuf::from("bad.yaml"),
            doc_index: 0,
            value: json!({ "not": "a k8s object" }),
        };

        let result = match_objects(&[bad_doc], &[]);
        assert!(result.is_err());
    }
}
