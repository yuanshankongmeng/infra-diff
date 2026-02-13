use serde_json::Value as JsonValue;

pub const DEFAULT_IGNORE_PATHS: &[&str] = &[
    "/metadata/creationTimestamp",
    "/metadata/resourceVersion",
    "/metadata/uid",
    "/metadata/generation",
    "/metadata/managedFields",
    "/status",
];

pub struct NormalizeConfig<'a> {
    pub ignore_paths: Vec<&'a str>,
    pub include_defaults: bool,
}

impl<'a> NormalizeConfig<'a> {
    pub fn new(user_ignores: &'a [String], include_defaults: bool) -> Self {
        let mut ignore_paths: Vec<&'a str> =
            user_ignores.iter().map(|s| s.as_str()).collect();
        if include_defaults {
            ignore_paths.extend_from_slice(DEFAULT_IGNORE_PATHS);
        }
        Self {
            ignore_paths,
            include_defaults,
        }
    }

    pub fn with_defaults(user_ignores: &'a [String]) -> Self {
        Self::new(user_ignores, true)
    }
}

/// Remove the value at an RFC 6901 JSON Pointer path.
/// Returns `true` if the value was found and removed.
pub fn remove_pointer(value: &mut JsonValue, pointer: &str) -> bool {
    if pointer.is_empty() || !pointer.starts_with('/') {
        return false;
    }

    let segments: Vec<String> = pointer[1..]
        .split('/')
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect();

    if segments.is_empty() {
        return false;
    }

    // Walk to the parent of the leaf.
    let (parent_segments, leaf) = segments.split_at(segments.len() - 1);
    let leaf = &leaf[0];

    let mut current = &mut *value;
    for seg in parent_segments {
        current = match current {
            JsonValue::Object(map) => match map.get_mut(seg.as_str()) {
                Some(v) => v,
                None => return false,
            },
            JsonValue::Array(arr) => match seg.parse::<usize>() {
                Ok(idx) => match arr.get_mut(idx) {
                    Some(v) => v,
                    None => return false,
                },
                Err(_) => return false,
            },
            _ => return false,
        };
    }

    // Remove the leaf.
    match current {
        JsonValue::Object(map) => map.remove(leaf.as_str()).is_some(),
        JsonValue::Array(arr) => match leaf.parse::<usize>() {
            Ok(idx) if idx < arr.len() => {
                arr.remove(idx);
                true
            }
            _ => false,
        },
        _ => false,
    }
}

/// Recursively sort all object keys for stable comparison.
pub fn sort_keys_recursive(value: &mut JsonValue) {
    match value {
        JsonValue::Object(map) => {
            // Drain entries, sort, reinsert.
            let mut entries: Vec<(String, JsonValue)> = map.into_iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            entries.sort_by(|(a, _), (b, _)| a.cmp(b));
            map.clear();
            for (k, mut v) in entries {
                sort_keys_recursive(&mut v);
                map.insert(k, v);
            }
        }
        JsonValue::Array(arr) => {
            for item in arr.iter_mut() {
                sort_keys_recursive(item);
            }
        }
        _ => {}
    }
}

/// Normalize a JSON value in-place: remove ignored paths, then sort keys.
pub fn normalize(value: &mut JsonValue, config: &NormalizeConfig) {
    for path in &config.ignore_paths {
        remove_pointer(value, path);
    }
    sort_keys_recursive(value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // ---- remove_pointer tests ----

    #[test]
    fn remove_pointer_top_level_key() {
        let mut v = json!({"a": 1, "b": 2});
        assert!(remove_pointer(&mut v, "/a"));
        assert_eq!(v, json!({"b": 2}));
    }

    #[test]
    fn remove_pointer_nested_key() {
        let mut v = json!({"metadata": {"uid": "abc", "name": "foo"}});
        assert!(remove_pointer(&mut v, "/metadata/uid"));
        assert_eq!(v, json!({"metadata": {"name": "foo"}}));
    }

    #[test]
    fn remove_pointer_nonexistent_path() {
        let mut v = json!({"a": 1});
        assert!(!remove_pointer(&mut v, "/b"));
        assert_eq!(v, json!({"a": 1}));
    }

    #[test]
    fn remove_pointer_tilde_escaping() {
        // RFC 6901: ~0 = ~, ~1 = /
        let mut v = json!({"a/b": 1, "c~d": 2, "e": 3});
        assert!(remove_pointer(&mut v, "/a~1b"));
        assert_eq!(v, json!({"c~d": 2, "e": 3}));
        assert!(remove_pointer(&mut v, "/c~0d"));
        assert_eq!(v, json!({"e": 3}));
    }

    #[test]
    fn remove_pointer_array_index() {
        let mut v = json!({"items": [10, 20, 30]});
        assert!(remove_pointer(&mut v, "/items/1"));
        assert_eq!(v, json!({"items": [10, 30]}));
    }

    #[test]
    fn remove_pointer_empty_and_invalid() {
        let mut v = json!({"a": 1});
        assert!(!remove_pointer(&mut v, ""));
        assert!(!remove_pointer(&mut v, "no-leading-slash"));
        assert_eq!(v, json!({"a": 1}));
    }

    // ---- sort_keys_recursive tests ----

    #[test]
    fn sort_keys_flat_object() {
        let mut v = json!({"z": 1, "a": 2, "m": 3});
        sort_keys_recursive(&mut v);
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["a", "m", "z"]);
    }

    #[test]
    fn sort_keys_nested_objects() {
        let mut v = json!({"b": {"y": 1, "x": 2}, "a": 3});
        sort_keys_recursive(&mut v);
        let outer_keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(outer_keys, vec!["a", "b"]);
        let inner_keys: Vec<&String> = v["b"].as_object().unwrap().keys().collect();
        assert_eq!(inner_keys, vec!["x", "y"]);
    }

    #[test]
    fn sort_keys_array_elements() {
        let mut v = json!([{"z": 1, "a": 2}, {"m": 3, "b": 4}]);
        sort_keys_recursive(&mut v);
        let keys0: Vec<&String> = v[0].as_object().unwrap().keys().collect();
        let keys1: Vec<&String> = v[1].as_object().unwrap().keys().collect();
        assert_eq!(keys0, vec!["a", "z"]);
        assert_eq!(keys1, vec!["b", "m"]);
    }

    #[test]
    fn sort_keys_scalar_noop() {
        let mut v = json!(42);
        sort_keys_recursive(&mut v);
        assert_eq!(v, json!(42));
    }

    // ---- normalize tests ----

    #[test]
    fn normalize_removes_defaults() {
        let mut v = json!({
            "apiVersion": "v1",
            "kind": "Service",
            "metadata": {
                "name": "my-svc",
                "uid": "abc-123",
                "resourceVersion": "999",
                "creationTimestamp": "2024-01-01T00:00:00Z",
                "generation": 3,
                "managedFields": [{"manager": "kubectl"}]
            },
            "status": {"loadBalancer": {}}
        });
        let config = NormalizeConfig::with_defaults(&[]);
        normalize(&mut v, &config);

        assert!(v.pointer("/metadata/uid").is_none());
        assert!(v.pointer("/metadata/resourceVersion").is_none());
        assert!(v.pointer("/metadata/creationTimestamp").is_none());
        assert!(v.pointer("/metadata/generation").is_none());
        assert!(v.pointer("/metadata/managedFields").is_none());
        assert!(v.pointer("/status").is_none());
        // Identity fields preserved.
        assert_eq!(v.pointer("/metadata/name").unwrap(), "my-svc");
        assert_eq!(v.pointer("/apiVersion").unwrap(), "v1");
    }

    #[test]
    fn normalize_preserves_identity_fields() {
        let mut v = json!({
            "metadata": {"name": "keep", "namespace": "default", "uid": "drop"}
        });
        let config = NormalizeConfig::with_defaults(&[]);
        normalize(&mut v, &config);
        assert_eq!(v.pointer("/metadata/name").unwrap(), "keep");
        assert_eq!(v.pointer("/metadata/namespace").unwrap(), "default");
        assert!(v.pointer("/metadata/uid").is_none());
    }

    #[test]
    fn normalize_user_supplied_paths() {
        let user = vec!["/spec/replicas".to_string()];
        let mut v = json!({"spec": {"replicas": 3, "selector": {}}});
        let config = NormalizeConfig::with_defaults(&user);
        normalize(&mut v, &config);
        assert!(v.pointer("/spec/replicas").is_none());
        assert!(v.pointer("/spec/selector").is_some());
    }

    #[test]
    fn normalize_missing_paths_graceful() {
        let mut v = json!({"a": 1});
        let config = NormalizeConfig::with_defaults(&[]);
        normalize(&mut v, &config);
        assert_eq!(v, json!({"a": 1}));
    }

    #[test]
    fn normalize_config_without_defaults() {
        let user = vec!["/custom".to_string()];
        let config = NormalizeConfig::new(&user, false);
        assert_eq!(config.ignore_paths, vec!["/custom"]);
        assert!(!config.include_defaults);
    }

    #[test]
    fn normalize_config_merging() {
        let user = vec!["/extra".to_string()];
        let config = NormalizeConfig::with_defaults(&user);
        assert!(config.ignore_paths.contains(&"/extra"));
        for default in DEFAULT_IGNORE_PATHS {
            assert!(config.ignore_paths.contains(default));
        }
    }

    #[test]
    fn normalize_sorts_keys() {
        let mut v = json!({"z": 1, "a": {"c": 3, "b": 2}});
        let config = NormalizeConfig::new(&[], false);
        normalize(&mut v, &config);
        let outer: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(outer, vec!["a", "z"]);
        let inner: Vec<&String> = v["a"].as_object().unwrap().keys().collect();
        assert_eq!(inner, vec!["b", "c"]);
    }
}
