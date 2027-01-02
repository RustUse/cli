# RustUse CLI

[![Crates.io](https://img.shields.io/crates/v/rustuse-cli.svg)](https://crates.io/crates/rustuse-cli)
[![Documentation](https://docs.rs/rustuse-cli/badge.svg)](https://docs.rs/rustuse-cli)
[![CI](https://github.com/RustUse/cli/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/RustUse/cli/actions/workflows/ci.yml)
[![CodeQL](https://github.com/RustUse/cli/actions/workflows/codeql.yml/badge.svg?branch=main)](https://github.com/RustUse/cli/actions/workflows/codeql.yml)
[![Trivy](https://github.com/RustUse/cli/actions/workflows/trivy.yml/badge.svg?branch=main)](https://github.com/RustUse/cli/actions/workflows/trivy.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.95.0-blue.svg)](https://www.rust-lang.org)
[![License](https://img.shields.io/crates/l/rustuse-cli.svg)](https://github.com/RustUse/cli#license)

`rustuse` is the command-line tool for discovering, adopting, inspecting, validating, and maintaining RustUse crates and repositories.

RustUse focuses on small, composable Rust crates. The CLI helps Rust users find and adopt those crates through Cargo, while providing RustUse maintainers with repository inspection, reporting, repair, and CI workflows.

The RustUse CLI is not a package manager and does not replace Cargo. It is a workflow layer built around Cargo, local repository inspection, and RustUse conventions.

> `rustuse-cli` is currently in beta. Command names, configuration formats, and generated output may change before the first stable release.

## Installation

Install a local development build from this repository:

```bash
cargo install --path . --locked --force
```

Installing `rustuse-cli` provides two binaries:

```text
rustuse
cargo-rustuse
```

The `cargo-rustuse` binary allows Cargo to invoke RustUse as a Cargo subcommand:

```bash
cargo rustuse <command>
```

For example, these command pairs are equivalent:

```bash
rustuse search geometry
cargo rustuse search geometry

rustuse info use-geometry
cargo rustuse info use-geometry

rustuse add use-geometry
cargo rustuse add use-geometry
```

## Quick start

Search the RustUse catalog:

```bash
rustuse search geometry
```

Inspect a catalog entry:

```bash
rustuse info use-geometry
```

Preview adding a RustUse crate:

```bash
rustuse add use-geometry --dry-run
```

Add the dependency through Cargo:

```bash
rustuse add use-geometry
```

Inspect local project files and optional RustUse configuration with `doctor`.

```bash
rustuse doctor .
```

Run `rustuse` without a subcommand in an interactive terminal to open the guided menu:

```bash
rustuse
```

## Command surface

Run `rustuse <command> --help` for the complete arguments and options supported by a command.

### Discovery and adoption

```bash
rustuse search <query> [--limit <count>]
rustuse info <name>
rustuse add <crate> [--mode cargo] [--dry-run]
rustuse list [path] [--all]
```

### Project tools

```bash
rustuse init [path] [--cargo-first] [--dry-run] [--force]
rustuse doctor [path]
rustuse docs
rustuse docs <name> [--api | --workspace]
```

### Catalog tools

```bash
rustuse catalog discover [path]
rustuse catalog generate [path] [--output <file>]
rustuse catalog check [path]
rustuse catalog info <name>
rustuse catalog search <query> [--limit <count>]
```

### Maintainer tools

```bash
rustuse dev inspect [path] [--fleet]
rustuse dev check [path] [--fleet] [--kind auto|facade] [--deny-warnings]
rustuse dev report [path] [--output <path>]
rustuse dev report [path] --fleet [--output <path>]
rustuse dev fix [path]
rustuse dev fix [path] --all
rustuse dev fix [path] --fleet [--repo <name>] --all [--write]
rustuse dev repair [path] --fleet [--repo <name>] --group <group> [--write]
rustuse dev fix [path] --all --write
rustuse dev repair [path] --group <group> [--write]
```

Run `rustuse dev` without a dev subcommand to open the guided maintainer menu.

### Automation

```bash
rustuse ci check [path] [--kind auto|facade] [--deny-warnings]
```

### CLI utilities

```bash
rustuse completions <shell>
rustuse upgrade [--dry-run]
rustuse ferris
```

### Unavailable in this beta

The names `check`, `diff`, `outdated`, `remove`, `update`, `dev new` and
`dev setup` are reserved. Source adoption through `add --mode own` is
also unavailable, including in a dry run. These operations are omitted
from guided menus and completion suggestions.

Invoking one exits with code 1 before accessing the target or starting
Cargo. With `--json`, stdout contains one object with `command`,
`status: "error"`, `code: "not-implemented"` and `message`.
Use `doctor` to inspect project configuration, `dev check` or `ci check`
to validate a facade, and Cargo to manage project dependency versions.

## Global flags

Global flags may be supplied before or after a subcommand:

```bash
rustuse --verbose search geometry
rustuse search geometry --verbose

rustuse --quiet doctor .
rustuse --json info use-geometry
rustuse --yes dev fix . --all
rustuse --non-interactive ci check .
```

Available global flags:

- `-v`, `--verbose` shows additional execution details.
- `-q`, `--quiet` prints only essential output.
- `--json` emits a JSON record on stdout. Shell completions, help and version output remain plain text. Argument parsing errors go to stderr.
- `--yes` skips prompts. Required commands and repair selectors must still be supplied.
- `--non-interactive` disables prompts and fails when required input has no default.
- `--fleet` selects a directory of repositories for `dev inspect`, `dev check`, `dev report`, `dev fix` and `dev repair`. Fleet repairs default to preview. Use repeatable `--repo NAME` for exact inclusion.

Guided menus and repair prompts require an interactive terminal.
Supply an explicit command and any required selectors when using `--yes`,
`--non-interactive`, `--json`, `--quiet` or redirected streams.

## Adoption model

RustUse crates are adopted through Cargo.

The built-in catalog powers `search`, `info`, `docs`, `add` and `list --all`.
Use `rustuse list --all` to see which entries this build knows about.
The local catalog tools can inspect additional repositories without
changing the built-in catalog.

External projects can depend on RustUse crates through Cargo without adding RustUse-specific configuration.

Use `rustuse init` only when a project should opt into optional RustUse-managed state through `rustuse.toml`.

## Adoption commands

### `search`

Searches the RustUse catalog for crates and primitives.

```bash
rustuse search geometry
rustuse search math
rustuse search slug
```

Use `--limit` to restrict the number of results:

```bash
rustuse search geometry --limit 10
```

### `info`

Shows catalog metadata for a RustUse crate, primitive, facade, or package.

```bash
rustuse info use-geometry
rustuse info use-combinatorics
```

### `add`

Adds a RustUse crate as a Cargo dependency.

RustUse checks the built-in entry for Cargo support and runs `cargo add <name>` in the current directory. It leaves `rustuse.toml` unchanged.

```bash
rustuse add use-geometry
rustuse add use-combinatorics
```

A preview checks the catalog entry without invoking Cargo. It cannot verify
registry availability or dependency resolution.

```bash
rustuse add use-geometry --dry-run
```

### `list`

`rustuse list` reads tracked primitives from the specified directory's
`rustuse.toml`. It requires that file. Use `--all` to list the built-in
catalog from any directory.

```bash
rustuse list .
rustuse list --all
```

## Project tools

### `init`

Creates `rustuse.toml`, `.rustuse/cache/` and `.rustuse/snapshots/`.
The generated configuration uses Cargo by default. `--cargo-first` makes
that choice explicit. An existing configuration is left alone unless you
supply `--force`, which replaces the file. Initialization checks the tracking
directories before replacing the configuration. It refuses linked tracking
directories and linked configuration destinations, including Windows
reparse points.

```bash
rustuse init
rustuse init .
```

Preview the planned files and directories without writing them:

```bash
rustuse init --dry-run
```

RustUse configuration is optional for Cargo-only adoption.

### `doctor`

Reports the presence of `Cargo.toml`, `rustuse.lock` and tracking directories,
and parses `rustuse.toml` when present. Use `--json` to read the diagnostic
status. A completed inspection can exit successfully with a warning or an
invalid configuration. Use Cargo directly to check a project's build.

```bash
rustuse doctor
rustuse --json doctor .
```

### `docs`

Prints RustUse website, API, or workspace documentation URLs.

```bash
rustuse docs
rustuse docs use-math
rustuse docs use-math --api
rustuse docs use-math --workspace
```

## Catalog tools

Run `catalog discover`, `catalog generate` and `catalog check` from a directory
containing repositories, or pass that directory as the path. They read the
`Cargo.toml` files of immediate child directories and select package names
beginning with `use-`. They do not recurse into `crates/`.

`catalog info` and `catalog search` use the built-in catalog.

### Discover local entries

```bash
rustuse catalog discover .
```

### Generate a Markdown list

The default output is a sorted bullet list. `--output` writes or replaces a
file in an existing directory. `--json` changes the response on stdout only.
The destination file still contains Markdown. The same file replacement
rules apply to catalogs and reports.

```bash
rustuse catalog generate .
rustuse catalog generate . --output rustuse-catalog.md
```

### Check local package names

The check fails on unreadable or malformed manifests and duplicate local
`use-*` package names. The JSON field `checked` counts matching packages.
An empty result is valid.

```bash
rustuse catalog check .
```

### Inspect an entry

```bash
rustuse catalog info use-geometry
```

### Search entries

```bash
rustuse catalog search geometry
rustuse catalog search geometry --limit 10
```

## Optional configuration

RustUse supports two configuration surfaces:

- standard Cargo package and workspace metadata in `Cargo.toml`
- optional RustUse-managed project state in `rustuse.toml`

Cargo remains authoritative for normal package identity and dependency configuration.

`rustuse.toml` is intended for RustUse-specific local workflow settings and managed project state. It is not required for projects that only consume RustUse crates through Cargo.

The configuration schema is still evolving during the beta release series. Use the files generated by the installed version of `rustuse init` as the source of truth for that version.

## Maintainer workflows

Maintainer workflows live under `rustuse dev`.

They are intended for RustUse facade repositories and development directories containing multiple RustUse repositories.

### Inspect a facade

```bash
cd use-fs
rustuse dev inspect .
```

`dev inspect` lists findings and exits successfully when inspection completes,
even if a facade has errors. `dev check` and `ci check` use the same
inspection and filters. Both checks fail on selected errors. Add
`--deny-warnings` to fail on selected warnings too. These commands are
read-only.

```bash
rustuse dev check . --deny-warnings
rustuse --json dev inspect . --severity error
```

JSON includes the invoked command, selected and overall status, issue
counts and an `issues` array with severity, code, path, message and repair
eligibility. Checks also include `passed`. A denied warning retains
`status: "warning"` and sets `passed` to false. A report identifies
`dev report` and its `subject` (`facade` or `fleet`).

For these workflows and repairs, a runtime failure before results are
available returns a JSON error record with a message and exits nonzero.
Argument parsing errors use stderr and exit code 2.

### Generate a facade report

```bash
cd use-fs
rustuse dev report .
rustuse dev report . --output reports/facade-health.md
```

When `--output` is omitted, RustUse writes the report inside the inspected facade root:

```text
rustuse-report.md
```

Reports write Markdown even with `--json`. Choose a dedicated report path.
An existing destination is overwritten. Relative `--output` paths resolve
from the current working directory. Missing parent directories are created.

Reports and generated catalogs reject symbolic links, Windows reparse
points and read-only files at the destination. They also reject the names
`Cargo.toml`, `Cargo.lock`, `rustuse.toml` and `rustuse.lock`. Choose a
trusted output directory. Each write stages a complete file there and
replaces only the selected directory entry, preserving other hard links.

A facade report may include:

- facade repository shape
- child crate discovery
- Cargo manifest health
- child crate inventory
- facade feature and dependency wiring
- package and workspace metadata
- standard file consistency
- CI and release surfaces
- documentation surfaces
- recommended actions

### Inspect, validate and repair a fleet

Run from the directory containing the repositories. From inside the CLI
repository, use `..` as the fleet path. Both binaries accept the same flags.

```bash
rustuse dev inspect . --fleet
rustuse --json dev check . --fleet --severity error
rustuse dev check . --fleet --deny-warnings
rustuse dev fix . --fleet --all
rustuse dev repair . --fleet --group workspace-shape
cargo rustuse --json dev fix . --fleet --group facade-wiring
rustuse dev repair . --fleet --code missing-docs-rs-all-features
```

Inspect, check and report accept repeatable `--code` and `--bucket` filters,
a minimum `--severity` and `--fixable`. Values within a filter are alternatives.
Different filters must all match. Check accepts `--kind auto`. An explicit
`--kind facade` conflicts with fleet mode. `ci check` stays single-facade.

Inspection succeeds with completed findings. Check exits 1 for selected
errors, denied selected warnings or an empty fleet. Missing supporting
repositories affect overall inventory status but do not add synthetic
findings to validation. An unreadable fleet root fails immediately. A
failed repository inspection leaves the other results available, marks
the scan incomplete and exits 1 even with filters. Direct linked aliases
and Windows reparse points are skipped. Linked crate directories, manifests
and managed inputs inside a facade prevent inspection of that facade.

Fix and repair default to preview. Use `--all` alone or combine repeatable
`--code` and `--group` selectors. A terminal can prompt for groups. Automation
requires explicit selection. Existing managed files are preserved.
`--replace-managed` is single-facade only.

**Controlled rollout**

Preview a single low-risk facade, review its proposed paths, findings and
skips, then use the same selectors for an authorized run. The examples
below assume a disposable test fleet containing use-demo and use-other.

```bash
rustuse dev fix . --fleet --repo use-demo --group managed-files
rustuse dev repair . --fleet --repo use-demo --group managed-files --write
cargo rustuse --json dev fix . --fleet --repo use-demo --repo use-other --all
rustuse --non-interactive --yes dev fix . --fleet --repo use-demo --all --write
```

Repeat `--repo` to include exact, case-sensitive discovered names in sorted
order. Names use the use- prefix and ASCII letters, digits, hyphens or
underscores. Empty, repeated, unknown, linked and path-like values fail.
Omission selects the entire fleet. A blocked facade stops the selected
batch before staging. Narrow the scope explicitly to investigate other
repositories independently. Inspect or report without selectors to review
the complete inventory.

Only `--write` requests changes. Without `--yes`, interactive execution shows
the scope and asks for confirmation (default no). JSON, quiet mode,
redirected streams, `CI` and `--non-interactive` require both flags for writes.
Verbose output never grants consent. Each invocation builds a fresh plan.
Confirmation applies to the retained plan in that process only.

**Execution safeguards**

Use trusted local checkouts and Git configuration. Git must be available,
with a valid HEAD, matching worktree root and resolved index. Detached HEAD
and valid linked worktrees are supported. Changes outside the destinations
are reported and preserved. Modified, staged, missing tracked, untracked
existing, ignored existing and nested repository destinations block writes.
The CLI requests read-only Git checks with optional locking disabled.
It never stages Git changes, stashes, commits, pushes or initializes a checkout.

Manifest snapshots, file and directory identity, permissions, links, Git
state and planned bytes are checked before authorization and again before
execution. Readiness cannot predict locks, disk exhaustion or every race.
Use exclusive access during writes. Existing dependency wiring may add a
version requirement using a child version. Package versions remain protected.
Legacy virtual workspaces keep their layout. Manual findings may remain.

Repositories run sequentially. Each stages replacement files and hard-link
backups on the destination filesystem. Publication is per file. Verification
checks contents, permissions, architecture, diagnostic regressions and
convergence before releasing backups. A failure stops the run and attempts
reverse rollback within the current batch. Earlier verified repositories
remain changed. Concurrent edits can prevent recovery. Inspect the reported
relative paths and retained backups alongside Git status and diff before
retrying. After a crash inspect any .rustuse-*.tmp artifacts manually.
There is no durable journal, automatic resume or fleet-wide rollback.

Review the Git diff and run repository-specific checks before expanding the
scope. Repeat the preview to verify convergence. An unchanged result can
still have unrelated findings. Successful previews, verified writes and
unchanged runs exit 0. Cancellation, missing authorization, blocked writes,
partial completion and operational failures exit 1. Parser errors exit 2.

**Reading fleet JSON**

- `repositories` retains the expected supporting repository count.
  `present_repositories` counts present supporting repositories and discovered
  facade directories, including those that failed inspection. `facades`
  counts successfully inspected facades. Unrelated directories are ignored.
- `selected_status` covers matching findings. `overall_status` also includes
  unfiltered findings and inventory warnings. Check adds `passed`.
  Inspect, check and previews provide ordered `results` with per-facade
  counts, architecture and issues. A legacy virtual workspace with a matching
  nested facade is a migration candidate. Review incomplete and invalid roots
  separately. Report retains its numeric `issues` field.
- `complete`, `failures` and `skipped_links` describe scan coverage.
  A blocked plan includes a reason in `results[].blocked`. A planning I/O
  failure sets `planning_failure` and makes the preview incomplete. A known
  policy block or a manual finding alone does not fail a completed preview.
- Preview diagnostics cover the selected inventory. `supported` indicates a repair
  descriptor, `fixable` means the default batch passes preflight and `planned`
  identifies edits in the requested selection. Review `plan.skipped` for
  withheld changes. `files_changed` includes both `files_modified` and
  `new_files`. Preview `files_written` and `files_created` remain zero.
- `execution.inventory_facades` records the original inspected count.
  `execution.repositories` gives readiness, reasons, skips, publication,
  verification and recovery outcomes in selection order. The embedded
  `results[].plan` remains the original preview. Top-level write counts
  subtract confirmed reversions. Inspect `recovery` paths whenever the
  final state is uncertain. `complete` describes inspection coverage.
  Use `execution.status` and the exit code for execution success.
  `--quiet` suppresses human output while preserving exit status.
  `--verbose` sends extra details to stderr.

### Qualify a fleet preview

Use `--qualify` on a fleet fix or repair preview to inspect changes without
refreshing tracking references. Both entry points use the same planner.
Use a new filename outside the fleet for each baseline to avoid overwriting
previous evidence. In Windows PowerShell 5.1 use `Set-Content -Encoding UTF8`
for JSON instead of the default UTF-16 redirection.

```sh
rustuse --json dev repair . --fleet --repo use-demo --code missing-managed-file --qualify
rustuse dev fix . --fleet --repo use-demo --code missing-managed-file --baseline before.json
```

Save the first command's complete JSON stdout as `before.json`. The second
command implies `--qualify` and compares a fresh preview with the saved
one. Both flags conflict with `--write`. Baselines must be regular UTF-8
files up to 64 MiB, with an optional BOM. The schema, canonical fleet root,
selected repository names and repair selectors must match. Treat reports as
private because they contain absolute paths, local filenames and branch names.

- `qualification.repositories` maps each inspected name to its readiness,
  selected destinations (create or modify), findings, planned findings and Git
  observation. Use the existing execution reasons for blocked destinations.
  A missing or unreadable Git observation has `git: null` and a `git_error`.
- Git status uses porcelain v2 XY codes with `??` for untracked paths.
  Renames appear as deletion and addition. Staged and unstaged counts can
  overlap. The changes map holds an array of XY codes per path so staged
  deletions and untracked replacements can coexist. Conflicts are counted separately. Ignored files and submodule
  changes are excluded. Non-UTF-8 status data makes the observation unavailable.
  An empty changes map describes Git-visible cleanliness only.
- Detached HEAD has no branch. An unborn branch has no HEAD commit.
  Upstream and ahead/behind describe locally available tracking data.
  No fetch runs. Missing counts are unknown.
- `qualification.comparison` shows added and removed findings, HEAD and branch
  drift, missing expected changes and unexpected paths. `selected_converged`
  means no selected edits remain on an unchanged, eligible preview.
  `matches_expected_status` also requires a clean eligible starting checkout,
  stable HEAD and branch, the expected untracked additions or unstaged edits,
  removal of planned findings and no new findings. Inspect the diff and rerun
  repository tests separately. Status cannot verify file bytes, prove execution
  order or establish that a repair caused the observed changes.
- Comparison differences are data. They do not change normal preview exit
  semantics. Invalid or incompatible baselines fail. Review `complete`,
  `failures`, `skipped_links` and `execution` before relying on a report.

### Generate a fleet report

A fleet is a RustUse development directory containing multiple repositories, including `use-*` facade repositories.

Example:

```text
git_local/
  .github/
  .github-private/
  cli/
  docs/
  infra/
  mcp/
  rustuse/
  use-geometry/
  use-math/
  use-quant/
  use-*
```

Generate the fleet report:

```bash
cd git_local
rustuse dev report . --fleet
rustuse dev report . --fleet --output reports/fleet-health.md
```

When `--output` is omitted, RustUse writes the report inside the inspected fleet root:

```text
rustuse-fleet-report.md
```

When `--output` is supplied, the same output-path rules used for facade reports apply.

The fleet directory does not need to be a Git repository. RustUse inspects the repositories contained within it.

A fleet report may include:

- development directory and repository discovery
- `use-*` facade discovery
- Git repository checks
- child crate and Cargo manifest counts
- facade inventory
- issue summaries
- category and metadata validation
- standard file consistency
- recommended actions

### Filter and interpret diagnostics

Use `--code`, `--bucket`, `--severity`, and `--fixable` with `ci check`,
`dev check`, `dev inspect`, or `dev report`. Severity is a minimum.
Filters select findings after inspection.

```bash
rustuse --json ci check . --fixable
rustuse dev report .. --fleet --severity error
```

A fixable finding has a planned edit in the default `dev fix --all` batch
that passes read-only preflight. This includes prerequisites supplied by
that batch. Narrower repair selections can skip dependent edits. Conflicting
metadata, explicit managed-file replacements, and unsafe batches require
manual review. Inspection never stages or writes repairs.

With filters, report `status`, errors, warnings, fixable counts and manual
counts describe the selected findings. `overall_status` covers all findings
and, for fleets, repository inventory checks. `total_issues` and `total_manifest_issues`
retain the unfiltered counts. Each issue in `--json ci check` includes a
`fixable` flag.

Fleet discovery visits direct `use-*` directories once and skips linked
aliases. A malformed manifest counts as a file and carries its diagnostic.
A missing root produces an error and adds no file to the count. Child
counts include named packages under `crates/` and exclude collisions with
the facade name. Legacy nested facades still receive migration diagnostics.

### Repair facade drift

`rustuse dev fix` and `rustuse dev repair` are equivalent. Both preview
changes by default and retain the invoked command name in their output.
Use `--code` for a specific diagnostic, `--group` for related repairs, or
`--all` for the full set. Review the preview before adding `--write`.

```bash
rustuse dev fix . --code missing-docs-rs-all-features
rustuse dev repair . --group workspace-dependencies
rustuse dev fix . --all
rustuse dev fix . --all --write
```

Manifest edits preserve comments, key order, line endings, and unrelated
values. Repairs add missing feature members without clearing custom ones.
Existing publication restrictions, alternate dependency sources, and
conflicting local metadata may need manual review. If the TOML layout
cannot be preserved, planning stops before any writes.

Broad repairs can create missing managed files. They leave existing files
intact, even with `--code invalid-managed-file`. To replace a file in full
with its template, specify its exact registered name. Repeat
`--replace-managed` for multiple names. This selector conflicts with `--all`.

```bash
rustuse dev repair . --replace-managed .editorconfig
rustuse dev repair . --replace-managed .editorconfig --write
```

A `review` status means some selected changes were skipped. Other changes
may still have been applied with `--write`. Check the paths and reasons in
the summary or the `skipped` list in `--json` output.

Run repairs against a single `use-*` directory with a readable root
`Cargo.toml`. A root package must match the directory name and have a
workspace or a `crates/` directory. Legacy virtual workspaces are accepted.
Repair refuses symbolic links and Windows reparse points in the supplied
path, managed files, and manifest paths.

Writes require a filesystem with hard link support. RustUse stages changes,
checks for stale inputs, and replaces files individually. If a write fails,
it attempts to undo earlier changes without overwriting subsequent edits.
Check the reported paths if rollback is incomplete. The batch cannot
guarantee recovery from a crash or simultaneous writers.

`--yes` never selects repairs or enables writes. For automation, specify
`--all`, `--code`, `--group` or `--replace-managed`. Only `--write`
applies changes. The guided maintainer menu previews the selected groups,
including `managed-files`.

Repair output uses `dry-run` for a pending preview, `fixed` after writing,
`ok` when no changes are needed and `review` whenever edits were skipped.
`files_changed` and `new_files` describe the plan. `files_written` and
`files_created` count completed writes and stay at zero during previews.

```bash
rustuse dev
```

## Facade maintenance model

A `use-*` repository contains both the facade package and the workspace
definition in its root `Cargo.toml`. Focused child packages live under
`crates/`. The facade exposes them through optional dependencies and
feature gates.

Child crates own behavior. Facades coordinate the public surface.

For a standalone package, the root package name must match the `use-*`
directory, `[workspace]` must explicitly declare `members = []`, and
`crates/` must be absent or empty. In this layout RustUse accepts zero
children without requesting `crates/*` or a workspace dependency table.
Declared dependencies, default members, the prelude and other repository
requirements still receive their usual checks. Fleet JSON continues to
classify this layout as `root-package`. Virtual workspaces and incomplete
child directories retain the existing diagnostics.

Facade responsibilities commonly include:

- optional child dependencies
- feature flags
- public re-exports
- prelude exports
- workspace metadata
- README discovery tables
- repository-level maintenance files

The CLI checks manifest structure, child dependency and feature wiring,
managed templates and the presence of expected files. Review Rust
re-exports, README tables and workflow behavior separately. File presence
alone cannot verify their contents.

For facade releases, the CLI accepts `.github/workflows/release.yml` or
the legacy `.github/workflows/release-plz-release.yml`. If both exist, reports
count one workflow and show `release.yml`. If neither exists, the CLI reports
one missing file at `release.yml`. The separate `release-plz-pr.yml` check
still applies.

A facade must not contain a child crate with the same package name as the facade itself. For example, `use-quant` must not contain `crates/use-quant`.

## Continuous integration

RustUse CI commands are designed for deterministic, non-interactive validation in local automation and hosted CI systems.

```bash
rustuse ci check .
```

Fail the command when warnings are found:

```bash
rustuse ci check . --deny-warnings
```

The CI surface is intended to remain:

- stable as an automation entry point
- non-interactive
- safe by default
- non-writing
- machine-friendly

Use `--json` where the selected CI workflow supports structured output.

## Shell completions

Generate a completion script for a supported shell:

```bash
rustuse completions bash
rustuse completions zsh
rustuse completions fish
rustuse completions powershell
```

The generated script is written to standard output so it can be redirected to the appropriate shell configuration location.

## Upgrading the CLI

Upgrade the installed RustUse CLI through Cargo:

```bash
rustuse upgrade
```

Preview the Cargo command without running it:

```bash
rustuse upgrade --dry-run
```

The upgrade workflow uses:

```text
cargo install rustuse-cli --force --locked
```

This installs the registry version selected by Cargo and can replace a local
beta build. The guided menu defaults to a preview. A direct `rustuse upgrade`
runs Cargo unless you pass `--dry-run`.

## Generated artifacts

`dev report` writes `rustuse-report.md` in a facade or `rustuse-fleet-report.md`
in a fleet by default. Use `--output <path>` to choose a different destination.
`init` creates project tracking state under `.rustuse/` and in `rustuse.toml`.

Generated reports should be deterministic where practical.

Report files may be committed when they are intentionally used as repository health snapshots. Cache and temporary managed state should follow the ignore policy of the repository using RustUse.

## CLI development

Format the code:

```bash
cargo fmt --all
```

Verify formatting:

```bash
cargo fmt --all -- --check
```

Build the CLI:

```bash
cargo build --workspace --locked
```

Run tests:

```bash
cargo test --workspace --locked
```

Run tests with all features:

```bash
cargo test --workspace --all-targets --all-features --locked
```

Run Clippy with warnings denied:

```bash
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
```

Generate private-item documentation without opening a browser:

```bash
cargo doc --workspace --all-features --locked --no-deps --document-private-items
```

Generate documentation and open it:

```bash
cargo doc --workspace --all-features --locked --no-deps --document-private-items --open
```

Install the current local build:

```bash
cargo install --path . --locked --force
```

### Verify the package

From a clean checkout, use Python 3.11 or newer to run the same package
checks as Linux CI. The verifier checks the actual crate archive, its Git
revision and lockfile, then runs the Rust tests from a temporary directory.

```bash
python3 -B -m unittest discover -s .github/scripts
python3 .github/scripts/verify_package.py
cargo publish --dry-run --locked --registry crates-io
```

The crate includes both binaries' sources, the library, the embedded repair
templates and the test suite. Test manifests use the `.toml.fixture` suffix
so Cargo includes them. Tests materialize them as `Cargo.toml` in disposable
workspaces. Add new embedded assets to both the package include list and
the archive checks.

### Release safeguards

When bumping the version, include `.github/release-notes/v<VERSION>.md`
in the same pull request. For example, version `0.2.0-beta.2` uses
`.github/release-notes/v0.2.0-beta.2.md`.
Start the UTF-8 file with `# RustUse CLI 0.2.0-beta.2`, using the exact
Cargo version without the leading `v`. Follow the heading with a nonempty
Markdown body. Keep earlier versions' files intact.

PR archive checks and release validation reject missing, empty or
mismatched notes and symlinks in the notes path. The draft uses the
complete file from the tagged commit. There is no fallback to generated
notes.

Pull requests exercise native archive creation without publishing. The
release workflow runs only for a newly pushed version tag. It verifies the
exact package version and requires the tagged commit to be reachable from
`main`. It checks the crate and performs a publication dry run before staging
any release assets.

Linux, Windows and both macOS architectures ship separate archives containing
`rustuse`, `cargo-rustuse`, the README and license files. The workflow checks
all four archives and stages them with `SHA256SUMS` in a GitHub draft.
Only the crates.io publication job requests an OIDC token. The GitHub release
becomes public after crate publication succeeds. Prereleases stay off the
latest release channel.

If publication is interrupted, check the registry and the GitHub draft
before retrying. Once the version exists on crates.io, retry only the
remaining GitHub release step.

## Design principles

The CLI is intentionally conservative.

- Inspection, reporting, checking, and dry-run workflows should be safe to repeat.
- Facade repairs require `--write`. Reports write to their selected destination.
- Cargo remains the dependency and package-management authority.
- Simple Cargo adoption does not require RustUse configuration.
- Command modules parse arguments, adapt them into RustUse workflows, and render results.
- RustUse workflow modules own repository and domain behavior.
- External-system adapters remain focused and reusable.

## License

RustUse is dual-licensed under either:

- Apache License, Version 2.0
- MIT License

You may choose either license at your option.

See `LICENSE-APACHE` and `LICENSE-MIT` for details.
