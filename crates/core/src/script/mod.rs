//! Node types defined by [Rhai](https://rhai.rs) scripts, so that nodes can
//! be added or fixed (e.g. when a website changes its HTML) by editing files
//! in the scripts directory, without rebuilding the application.
//!
//! Each `*.rhai` file may declare:
//!
//! * `fn types()`: record types (data types produced by scripts), with the
//!   functions computing their capabilities;
//! * `fn node()`: the signature of a node (kind, title, ports, parameters),
//!   together with `fn run(..)`, taking one argument per input.
//!
//! Files declaring neither are libraries that other scripts can `import`.
//! The format and the functions available to scripts are documented in
//! `scripts/README.md`.

mod declaration;
mod host;
mod intern;
mod item;
mod loader;
mod record;
mod runner;

#[cfg(test)]
mod tests;

pub use loader::{ScriptError, Scripts, TestResult};

use std::path::PathBuf;

/// Result of the functions available to scripts.
type ScriptResult<T> = Result<T, Box<rhai::EvalAltResult>>;

const DIR_NAME: &str = "scripts";

/// Where the scripts are: `CORROSINT_SCRIPTS` if set, otherwise the first
/// `scripts` directory found in the current directory, next to the executable
/// or in one of its parents (which finds the repository's scripts when
/// running from `target/`).
pub fn default_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("CORROSINT_SCRIPTS") {
        return dir.into();
    }
    let exe_dirs: Vec<PathBuf> = std::env::current_exe()
        .ok()
        .map(|exe| {
            exe.ancestors()
                .skip(1)
                .map(|dir| dir.join(DIR_NAME))
                .collect()
        })
        .unwrap_or_default();
    std::iter::once(PathBuf::from(DIR_NAME))
        .chain(exe_dirs)
        .find(|dir| dir.is_dir())
        .unwrap_or_else(|| PathBuf::from(DIR_NAME))
}

/// The scripts shipped in the repository.
#[cfg(test)]
pub(crate) fn bundled_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts")
}

/// The node types of the scripts shipped in the repository.
#[cfg(test)]
pub(crate) fn bundled_registry() -> crate::graph::Registry {
    let loaded = loader::load(&bundled_dir());
    assert!(loaded.errors.is_empty(), "{:#?}", loaded.errors);
    loaded.registry
}
