// src/cli.rs
//
// CLI definitions for infra-diff.
//
// Usage examples:
//   infra-diff diff old.yaml new.yaml
//   infra-diff diff ./manifests/old ./manifests/new --focus Deployment,Service --namespace default --risk
//   infra-diff diff a.yaml b.yaml --ignore /metadata/annotations/kubectl.kubernetes.io~1last-applied-configuration
//
// Notes:
// - `--ignore` uses JSON Pointer syntax (RFC 6901). "/" must be escaped as "~1" in keys.
// - `--focus` accepts a comma-separated list (e.g. "Deployment,Service").
// - `--format` can be used to request JSON output later.

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Debug, Clone, Parser)]
#[command(
    name = "infra-diff",
    version,
    about = "Kubernetes/infra manifest diff with human-friendly summaries",
    long_about = None
)]
pub struct Cli {
    /// Increase verbosity (-v, -vv, -vvv)
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    pub verbose: u8,

    /// Disable colored output
    #[arg(long, global = true)]
    pub no_color: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Compare two files or directories of YAML manifests
    Diff(DiffArgs),
}

/// Output format for report
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum OutputFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, Args)]
pub struct DiffArgs {
    /// Old manifests path (file or directory)
    pub old: PathBuf,

    /// New manifests path (file or directory)
    pub new: PathBuf,

    /// Output format (text or json)
    #[arg(long, value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,

    /// Only include these Kinds (comma-separated), e.g. "Deployment,Service"
    ///
    /// If omitted, all kinds are included.
    #[arg(long)]
    pub focus: Option<String>,

    /// Only include resources in this namespace.
    ///
    /// Note: cluster-scoped resources have no namespace and will be excluded if this is set.
    #[arg(long)]
    pub namespace: Option<String>,

    /// JSON Pointer paths to remove before diffing (repeatable).
    ///
    /// Example:
    ///   --ignore /status
    ///   --ignore /metadata/managedFields
    ///
    /// If you need to address keys containing '/', escape it as "~1" per RFC 6901.
    #[arg(long, value_name = "JSON_POINTER", action = clap::ArgAction::Append)]
    pub ignore: Vec<String>,

    /// Show per-object raw structural diff (JSON pointer operations)
    #[arg(long)]
    pub raw: bool,

    /// Highlight risky changes (simple heuristics)
    #[arg(long)]
    pub risk: bool,

    /// Fail with non-zero exit code if there are any changes.
    #[arg(long)]
    pub fail_on_change: bool,
}

impl DiffArgs {
    /// Parse `--focus` (comma-separated kinds) into a normalized Vec<String>.
    pub fn focus_kinds(&self) -> Option<Vec<String>> {
        self.focus.as_ref().map(|s| {
            s.split(',')
                .map(|k| k.trim())
                .filter(|k| !k.is_empty())
                .map(|k| k.to_string())
                .collect::<Vec<_>>()
        })
    }

    /// Convenience: returns true if this kind is allowed by `--focus`.
    pub fn kind_allowed(&self, kind: &str) -> bool {
        match self.focus_kinds() {
            None => true,
            Some(kinds) => kinds.iter().any(|k| k == kind),
        }
    }
}

/// Helper to validate paths exist early (optional; call from main).
pub fn ensure_exists(path: &PathBuf, label: &str) -> Result<(), String> {
    if path.exists() {
        Ok(())
    } else {
        Err(format!("{label} path does not exist: {}", path.display()))
    }
}
