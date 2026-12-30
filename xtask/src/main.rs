#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, ExitCode};

use cargo_metadata::MetadataCommand;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "xtask", about = "Kata workspace automation and CI enforcement")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Enforce crate layering rules across the Kata workspace.
    Layers,
    /// Run full local CI checks (layers, fmt, clippy, workspace tests).
    Ci,
    /// Update visual golden PNG baselines with `KATA_BLESS_GOLDENS=1`.
    BlessGoldens,
}

/// Allowed internal workspace dependencies for each crate.
/// Headless core crates MUST NEVER depend on UI, windowing, or GPU crates.
fn allowed_workspace_deps() -> BTreeMap<&'static str, &'static [&'static str]> {
    BTreeMap::from([
        ("kata-primitives", &[][..]),
        ("kata-model", &["kata-primitives"][..]),
        ("kata-ooxml", &["kata-primitives", "kata-model"][..]),
        ("kata-layout", &["kata-primitives", "kata-model"][..]),
        ("kata-review", &["kata-primitives", "kata-model"][..]),
        (
            "kata-io",
            &["kata-primitives", "kata-model", "kata-layout", "kata-ooxml"][..],
        ),
        ("kata-render", &["kata-primitives", "kata-layout"][..]),
        (
            "kata-ui",
            &[
                "kata-primitives",
                "kata-model",
                "kata-layout",
                "kata-review",
                "kata-io",
                "kata-render",
            ][..],
        ),
        (
            "kata-app",
            &[
                "kata-primitives",
                "kata-model",
                "kata-layout",
                "kata-ooxml",
                "kata-review",
                "kata-io",
                "kata-render",
                "kata-ui",
            ][..],
        ),
        (
            "kata-mcp",
            &[
                "kata-primitives",
                "kata-model",
                "kata-ooxml",
                "kata-layout",
                "kata-review",
                "kata-io",
            ][..],
        ),
        (
            "kata-test-harness",
            &[
                "kata-primitives",
                "kata-model",
                "kata-ooxml",
                "kata-layout",
                "kata-review",
                "kata-io",
                "kata-render",
                "kata-ui",
                "kata-app",
                "kata-mcp",
            ][..],
        ),
        ("xtask", &[][..]),
    ])
}

/// External crates strictly forbidden inside headless core crates.
const HEADLESS_CORE_CRATES: &[&str] = &[
    "kata-primitives",
    "kata-model",
    "kata-ooxml",
    "kata-layout",
    "kata-review",
    "kata-io",
    "kata-mcp",
];

const FORBIDDEN_GUI_EXTERNAL_DEPS: &[&str] = &[
    "winit",
    "wgpu",
    "vello",
    "vello_cpu",
    "softbuffer",
    "taffy",
    "accesskit",
    "accesskit_winit",
];

fn check_layers() -> Result<(), String> {
    let metadata = MetadataCommand::new()
        .no_deps()
        .exec()
        .map_err(|e| format!("failed to run cargo metadata: {e}"))?;

    let allowed = allowed_workspace_deps();
    let workspace_names: BTreeSet<String> = metadata
        .workspace_packages()
        .into_iter()
        .map(|p| p.name.clone())
        .collect();

    let mut violations = Vec::new();

    for pkg in metadata.workspace_packages() {
        let pkg_name = pkg.name.as_str();
        let Some(allowed_deps) = allowed.get(pkg_name) else {
            violations.push(format!("Unregistered workspace crate in xtask: {pkg_name}"));
            continue;
        };

        for dep in &pkg.dependencies {
            if dep.kind != cargo_metadata::DependencyKind::Normal {
                continue;
            }
            if workspace_names.contains(&dep.name) && !allowed_deps.contains(&dep.name.as_str()) {
                violations.push(format!(
                    "Layer violation: `{pkg_name}` depends on workspace crate `{}` (allowed: {allowed_deps:?})",
                    dep.name
                ));
            }
            if HEADLESS_CORE_CRATES.contains(&pkg_name)
                && FORBIDDEN_GUI_EXTERNAL_DEPS.contains(&dep.name.as_str())
            {
                violations.push(format!(
                    "Headless core violation: `{pkg_name}` must not depend on GUI/GPU crate `{}`",
                    dep.name
                ));
            }
        }
    }

    if violations.is_empty() {
        println!(
            "Layer check PASSED ({} workspace crates verified).",
            workspace_names.len()
        );
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

fn run_step(label: &str, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<(), String> {
    println!("==> {label}");
    let mut cmd = Command::new(program);
    cmd.args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let status = cmd
        .status()
        .map_err(|e| format!("failed to spawn `{program}`: {e}"))?;
    if !status.success() {
        return Err(format!("step `{label}` failed with exit status {status}"));
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let res = match cli.cmd {
        Cmd::Layers => check_layers(),
        Cmd::Ci => check_layers()
            .and_then(|()| {
                run_step(
                    "cargo fmt --check",
                    "cargo",
                    &["fmt", "--all", "--", "--check"],
                    &[],
                )
            })
            .and_then(|()| {
                run_step(
                    "cargo clippy",
                    "cargo",
                    &[
                        "clippy",
                        "--workspace",
                        "--all-targets",
                        "--",
                        "-D",
                        "warnings",
                    ],
                    &[],
                )
            })
            .and_then(|()| {
                run_step(
                    "cargo test --workspace",
                    "cargo",
                    &["test", "--workspace", "--no-fail-fast"],
                    &[],
                )
            }),
        Cmd::BlessGoldens => run_step(
            "bless visual golden baselines",
            "cargo",
            &["test", "-p", "kata-test-harness", "--test", "visual_golden"],
            &[("KATA_BLESS_GOLDENS", "1")],
        ),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("xtask error:\n{err}");
            ExitCode::FAILURE
        }
    }
}
