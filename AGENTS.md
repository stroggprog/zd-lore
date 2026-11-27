# AGENTS.md

Guidance for AI agents (and humans) working on zd-ccv-2.

## Project
projname and a description of project

## README

Do not mention files or directories that are excluded by `.gitignore`
(e.g. `install.sh`, `samples/`, `makezips`) in `README.md` - the
README documents what a fresh clone contains and can build. Exception:
the build output directory `target/` may be referenced so the README
can say where the built application binary is.

## Build and commit rules

- Every build increments the `build` field in `src/version.rs`
  (mirrored in `Cargo.toml`), as part of the same commit, so HEAD
  always matches the shipped binary's version (PLAN.md, Versioning).
- Commit **and push** after each build. Never leave finished work
  uncommitted or unpushed.
- `major` and `minor` change only when the user instructs it.
- Commit messages state what stage or part was built/changed.
