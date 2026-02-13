mod cli;
mod diff;
mod key;
mod load;
mod matching;
mod normalize;
mod summary;

use clap::Parser;
use color_eyre::eyre::Result;

use cli::{Cli, Command};
use diff::DiffConfig;
use load::LoadOptions;
use normalize::NormalizeConfig;

fn main() -> Result<()> {
    color_eyre::install()?;

    let cli = Cli::parse();

    match &cli.command {
        Command::Diff(args) => {
            cli::ensure_exists(&args.old, "old").map_err(|e| color_eyre::eyre::eyre!(e))?;
            cli::ensure_exists(&args.new, "new").map_err(|e| color_eyre::eyre::eyre!(e))?;

            // Load manifests.
            let opts = LoadOptions::default();
            let (old_docs, new_docs) = load::load_two_paths(&args.old, &args.new, &opts)?;

            // Normalize: strip ignored paths + sort keys.
            let norm_config = NormalizeConfig::with_defaults(&args.ignore);
            let mut old_docs = old_docs;
            let mut new_docs = new_docs;
            for doc in &mut old_docs {
                normalize::normalize(&mut doc.value, &norm_config);
            }
            for doc in &mut new_docs {
                normalize::normalize(&mut doc.value, &norm_config);
            }

            // Filter by --focus and --namespace if provided.
            let old_docs = filter_docs(&old_docs, args);
            let new_docs = filter_docs(&new_docs, args);

            // Match objects between old and new.
            let match_result = matching::match_objects(&old_docs, &new_docs)?;

            // Build the diff report.
            let diff_config = DiffConfig::default();
            let report = summary::build_report(&match_result, &diff_config);

            // Render output.
            render_text(&report, args);

            // Exit code.
            if args.fail_on_change
                && (!report.added.is_empty()
                    || !report.removed.is_empty()
                    || !report.modified.is_empty())
            {
                std::process::exit(1);
            }
        }
    }

    Ok(())
}

fn filter_docs(docs: &[load::LoadedDoc], args: &cli::DiffArgs) -> Vec<load::LoadedDoc> {
    docs.iter()
        .filter(|doc| {
            let kind_ok = key::get_kind(&doc.value)
                .map(|k| args.kind_allowed(k))
                .unwrap_or(true);
            let ns_ok = match &args.namespace {
                Some(ns) => key::get_namespace(&doc.value)
                    .map(|n| n == ns.as_str())
                    .unwrap_or(false),
                None => true,
            };
            kind_ok && ns_ok
        })
        .cloned()
        .collect()
}

fn render_text(report: &summary::DiffReport, args: &cli::DiffArgs) {
    if report.added.is_empty() && report.removed.is_empty() && report.modified.is_empty() {
        println!("No changes detected.");
        return;
    }

    // Added objects.
    for key in &report.added {
        println!("+ {}", key.display());
    }

    // Removed objects.
    for key in &report.removed {
        println!("- {}", key.display());
    }

    // Modified objects.
    for obj in &report.modified {
        println!("~ {}", obj.key.display());
        for change in &obj.summary.changes {
            println!("    {}: {}", change.label, change.description);
        }
        if args.raw {
            for op in &obj.ops {
                println!("    [raw] {}", format_raw_op(op));
            }
        }
    }
}

fn format_raw_op(op: &diff::DiffOp) -> String {
    match op {
        diff::DiffOp::Add { path, value } => {
            format!("add {} = {}", path, value)
        }
        diff::DiffOp::Remove { path, value } => {
            format!("remove {} (was {})", path, value)
        }
        diff::DiffOp::Replace { path, old, new } => {
            format!("replace {} : {} -> {}", path, old, new)
        }
    }
}
