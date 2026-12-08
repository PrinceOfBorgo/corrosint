//! Helpers for the `test()` functions of scripts: `assert`, `assert_eq` and
//! `read_file` (fixtures, data files).

use {
    crate::script::ScriptResult,
    rhai::{Dynamic, Engine, NativeCallContext},
    std::path::{Component, Path, PathBuf},
};

pub(super) fn register(engine: &mut Engine, dir: &Path) {
    let dir = dir.to_owned();
    engine
        .register_fn("assert", |condition: bool| assert(condition, ""))
        .register_fn("assert", assert)
        .register_fn(
            "assert_eq",
            |ctx: NativeCallContext, actual: Dynamic, expected: Dynamic| {
                assert_eq(ctx, actual, expected, "")
            },
        )
        .register_fn("assert_eq", assert_eq)
        .register_fn("read_file", move |path: &str| read_file(&dir, path));
}

fn assert(condition: bool, message: &str) -> ScriptResult<()> {
    if condition {
        Ok(())
    } else if message.is_empty() {
        Err("assertion failed".into())
    } else {
        Err(format!("assertion failed: {message}").into())
    }
}

/// Compares with the script's own `==`, so that e.g. arrays and maps are
/// compared item by item. Values of different types are never equal.
fn assert_eq(
    ctx: NativeCallContext,
    actual: Dynamic,
    expected: Dynamic,
    message: &str,
) -> ScriptResult<()> {
    let equal = actual.type_id() == expected.type_id()
        && ctx
            .call_native_fn::<bool>("==", (actual.clone(), expected.clone()))
            .map_err(|error| format!("cannot compare `{}` values: {error}", actual.type_name()))?;
    if equal {
        return Ok(());
    }
    let mut error = String::from("assertion failed");
    if !message.is_empty() {
        error += &format!(": {message}");
    }
    error += &format!("\n  actual:   {}", describe(&actual));
    error += &format!("\n  expected: {}", describe(&expected));
    Err(error.into())
}

fn describe(value: &Dynamic) -> String {
    format!("{value:?} ({})", value.type_name())
}

/// Text of the file at `path`, relative to the scripts directory `dir`.
fn read_file(dir: &Path, path: &str) -> ScriptResult<String> {
    let file = resolve(dir, path)?;
    std::fs::read_to_string(&file).map_err(|error| format!("cannot read `{path}`: {error}").into())
}

/// `dir/path`, refusing paths that could lead outside `dir` (absolute paths,
/// `..`, drive prefixes, or links pointing elsewhere).
fn resolve(dir: &Path, path: &str) -> ScriptResult<PathBuf> {
    let relative = Path::new(path);
    let normal = relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)));
    if path.trim().is_empty() || !normal {
        return Err(format!(
            "`{path}` must be a path relative to the scripts directory, without `..`"
        )
        .into());
    }

    let not_found = |error: std::io::Error| format!("cannot read `{path}`: {error}");
    let root = dir.canonicalize().map_err(not_found)?;
    let file = dir.join(relative).canonicalize().map_err(not_found)?;
    if !file.starts_with(&root) {
        return Err(format!("`{path}` points outside the scripts directory").into());
    }
    Ok(file)
}
