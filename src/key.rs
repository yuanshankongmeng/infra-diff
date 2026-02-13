// src/key.rs
//
// Object identity + extraction for Kubernetes-style manifests.
// Key = (apiVersion, kind, namespace, name)
//
// Notes:
// - namespace defaults to "" for cluster-scoped resources or missing namespace
// - you can later decide to treat namespace-less as "default" for namespaced kinds,
//   but for infra diff it’s usually better to preserve the raw value.
// - `ObjectKey::display()` is helpful for reporting.

use color_eyre::eyre::{eyre, Result};
use serde_json::Value as JsonValue;
use std::cmp::Ordering;
use std::fmt;

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct ObjectKey {
    pub api_version: String,
    pub kind: String,
    pub namespace: String,
    pub name: String,
}

impl ObjectKey {
    pub fn new(api_version: impl Into<String>, kind: impl Into<String>, namespace: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            api_version: api_version.into(),
            kind: kind.into(),
            namespace: namespace.into(),
            name: name.into(),
        }
    }

    /// Human-readable identifier used in reports.
    /// Format: "<kind> <namespace>/<name>" (namespace omitted if empty)
    pub fn display(&self) -> String {
        if self.namespace.is_empty() {
            format!("{} {}", self.kind, self.name)
        } else {
            format!("{} {}/{}", self.kind, self.namespace, self.name)
        }
    }

    /// Stable string for sorting (apiVersion first to separate e.g. networking.k8s.io/v1).
    pub fn sort_key(&self) -> String {
        format!(
            "{}|{}|{}|{}",
            self.api_version, self.kind, self.namespace, self.name
        )
    }
}

impl Ord for ObjectKey {
    fn cmp(&self, other: &Self) -> Ordering {
        self.sort_key().cmp(&other.sort_key())
    }
}

impl PartialOrd for ObjectKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for ObjectKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.namespace.is_empty() {
            write!(f, "{} {}", self.kind, self.name)
        } else {
            write!(f, "{} {}/{}", self.kind, self.namespace, self.name)
        }
    }
}

/// Extract ObjectKey from a JSON manifest.
/// Returns an error if required fields are missing.
pub fn extract_object_key(v: &JsonValue) -> Result<ObjectKey> {
    let api_version = v
        .get("apiVersion")
        .and_then(|x| x.as_str())
        .ok_or_else(|| eyre!("missing or non-string field: apiVersion"))?;

    let kind = v
        .get("kind")
        .and_then(|x| x.as_str())
        .ok_or_else(|| eyre!("missing or non-string field: kind"))?;

    let meta = v
        .get("metadata")
        .and_then(|x| x.as_object())
        .ok_or_else(|| eyre!("missing or non-object field: metadata"))?;

    let name = meta
        .get("name")
        .and_then(|x| x.as_str())
        .ok_or_else(|| eyre!("missing or non-string field: metadata.name"))?;

    let namespace = meta
        .get("namespace")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();

    Ok(ObjectKey::new(api_version, kind, namespace, name))
}

/// Best-effort extraction that returns None when missing required identity.
/// Useful if you want to keep parsing but skip non-k8s docs.
pub fn try_extract_object_key(v: &JsonValue) -> Option<ObjectKey> {
    let api_version = v.get("apiVersion")?.as_str()?;
    let kind = v.get("kind")?.as_str()?;
    let meta = v.get("metadata")?.as_object()?;
    let name = meta.get("name")?.as_str()?;
    let namespace = meta.get("namespace").and_then(|x| x.as_str()).unwrap_or("");
    Some(ObjectKey::new(api_version, kind, namespace, name))
}

/// Convenience getters used by filtering/reporting.
pub fn get_kind(v: &JsonValue) -> Option<&str> {
    v.get("kind").and_then(|x| x.as_str())
}

pub fn get_namespace(v: &JsonValue) -> Option<&str> {
    v.get("metadata")?
        .get("namespace")
        .and_then(|x| x.as_str())
}

pub fn get_name(v: &JsonValue) -> Option<&str> {
    v.get("metadata")?
        .get("name")
        .and_then(|x| x.as_str())
}
