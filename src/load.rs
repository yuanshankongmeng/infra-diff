// src/load.rs
//
// Manifest loader for infra-diff.
// - Supports file or directory input
// - Parses single YAML or multi-doc YAML streams (---)
// - Collects Kubernetes-like objects as serde_json::Value
// - Skips empty/null documents
//
// Suggested deps in Cargo.toml:
//   walkdir = "2"
//   serde = { version = "1", features = ["derive"] }
//   serde_yaml = "0.9"
//   serde_json = "1"
//   color-eyre = "0.6"

use color_eyre::eyre::{eyre, Context, Result};
use serde::Deserialize;
use serde_json::Value as JsonValue;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct LoadedDoc {
    /// Source file path
    pub source: PathBuf,
    /// 0-based document index within a YAML stream
    pub doc_index: usize,
    /// Parsed doc as JSON Value
    pub value: JsonValue,
}

#[derive(Debug, Clone)]
pub struct LoadOptions {
    /// If true, include non-Kubernetes docs too (docs missing kind/metadata.name).
    /// If false, we still load them but they can be filtered later by the caller.
    pub include_non_k8s_docs: bool,

    /// If true, follow symlinks when walking a directory.
    pub follow_symlinks: bool,
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self {
            include_non_k8s_docs: true,
            follow_symlinks: false,
        }
    }
}

/// Load all YAML documents from a file or directory.
/// - For a directory, this walks recursively and loads *.yaml / *.yml files.
/// - Returns a flat list of LoadedDoc (one per YAML document).
pub fn load_path(path: &Path, opts: &LoadOptions) -> Result<Vec<LoadedDoc>> {
    if path.is_file() {
        load_file(path, opts)
    } else if path.is_dir() {
        load_dir(path, opts)
    } else {
        Err(eyre!("path is neither file nor directory: {}", path.display()))
    }
}

/// Load YAML documents from a single file.
pub fn load_file(file: &Path, opts: &LoadOptions) -> Result<Vec<LoadedDoc>> {
    let content = fs::read_to_string(file)
        .wrap_err_with(|| format!("failed to read file {}", file.display()))?;

    parse_yaml_stream(&content, file, opts)
        .wrap_err_with(|| format!("failed to parse yaml in {}", file.display()))
}

/// Load YAML documents from all *.yaml/*.yml files in a directory (recursive).
pub fn load_dir(dir: &Path, opts: &LoadOptions) -> Result<Vec<LoadedDoc>> {
    let mut out = Vec::new();

    let walker = WalkDir::new(dir).follow_links(opts.follow_symlinks);

    for entry in walker {
        let entry = entry.wrap_err("walkdir error")?;
        if !entry.file_type().is_file() {
            continue;
        }

        let p = entry.path();
        if !is_yaml_file(p) {
            continue;
        }

        // Read + parse each file; continue on errors? MVP: fail-fast (better for CLI).
        let docs = load_file(p, opts)?;
        out.extend(docs);
    }

    Ok(out)
}

/// Parse a YAML stream (single or multi-doc) into LoadedDoc entries.
fn parse_yaml_stream(content: &str, source: &Path, opts: &LoadOptions) -> Result<Vec<LoadedDoc>> {
    let mut out = Vec::new();

    // serde_yaml supports parsing a stream via Deserializer::from_str
    let deserializers = serde_yaml::Deserializer::from_str(content);

    for (i, doc) in deserializers.enumerate() {
        let yaml_val = serde_yaml::Value::deserialize(doc)
            .wrap_err_with(|| format!("yaml doc #{i} deserialize failed"))?;

        if is_empty_yaml_doc(&yaml_val) {
            continue;
        }

        // Convert YAML Value -> JSON Value.
        let json_val: JsonValue = serde_json::to_value(yaml_val)
            .wrap_err_with(|| format!("yaml doc #{i} conversion to json failed"))?;

        // Optional: allow caller to skip non-k8s docs at load-time
        if !opts.include_non_k8s_docs && !looks_like_k8s_object(&json_val) {
            continue;
        }

        out.push(LoadedDoc {
            source: source.to_path_buf(),
            doc_index: i,
            value: json_val,
        });
    }

    Ok(out)
}

/// Lightweight check: does it look like a Kubernetes object?
/// (Not strict validation; just a heuristic.)
fn looks_like_k8s_object(v: &JsonValue) -> bool {
    let kind_ok = v.get("kind").and_then(|x| x.as_str()).is_some();
    let name_ok = v
        .get("metadata")
        .and_then(|m| m.get("name"))
        .and_then(|x| x.as_str())
        .is_some();
    kind_ok && name_ok
}

fn is_yaml_file(p: &Path) -> bool {
    match p.extension().and_then(OsStr::to_str) {
        Some(ext) => {
            let e = ext.to_ascii_lowercase();
            e == "yaml" || e == "yml"
        }
        None => false,
    }
}

/// Treat `null`, empty map `{}`, empty sequence `[]`, or empty string as "empty doc".
fn is_empty_yaml_doc(v: &serde_yaml::Value) -> bool {
    use serde_yaml::Value::*;
    match v {
        Null => true,
        String(s) => s.trim().is_empty(),
        Sequence(seq) => seq.is_empty(),
        Mapping(map) => map.is_empty(),
        _ => false,
    }
}

/// Utility for attaching source context to any error (handy elsewhere).
pub fn doc_label(doc: &LoadedDoc) -> String {
    format!("{}#{}", doc.source.display(), doc.doc_index)
}

/// Optional helper: load two inputs (old/new) and return them.
/// This is mostly convenience for main wiring.
pub fn load_two_paths(old: &Path, new: &Path, opts: &LoadOptions) -> Result<(Vec<LoadedDoc>, Vec<LoadedDoc>)> {
    let a = load_path(old, opts).wrap_err_with(|| format!("loading old: {}", old.display()))?;
    let b = load_path(new, opts).wrap_err_with(|| format!("loading new: {}", new.display()))?;
    Ok((a, b))
}
