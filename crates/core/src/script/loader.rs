//! Loading of a scripts directory into a [`Registry`].

use {
    super::{
        declaration::{NodeDeclaration, Types, is_builtin_type},
        host,
        record::RecordType,
        runner::ScriptNode,
    },
    crate::graph::{NodeType, Registry},
    anyhow::{Context as _, Result, anyhow, ensure},
    rhai::{AST, Array, Dynamic, Engine, Scope},
    std::{
        collections::{HashMap, HashSet},
        fmt,
        path::{Path, PathBuf},
        sync::Arc,
    },
};

/// A script that could not be loaded.
#[derive(Clone, Debug)]
pub struct ScriptError {
    pub path: PathBuf,
    pub message: String,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path.display(), self.message)
    }
}

/// Outcome of the `test()` function of a script.
#[derive(Clone, Debug)]
pub struct TestResult {
    pub path: PathBuf,
    /// The error message if the test failed.
    pub result: Result<(), String>,
}

/// A script defining `fn test()`.
struct ScriptTest {
    path: PathBuf,
    ast: Arc<AST>,
}

/// The node types defined by a scripts directory.
pub struct Scripts {
    dir: PathBuf,
    registry: Arc<Registry>,
    errors: Vec<ScriptError>,
    /// Script defining each node kind.
    sources: HashMap<&'static str, PathBuf>,
    engine: Arc<Engine>,
    tests: Vec<ScriptTest>,
}

impl Scripts {
    /// Loads every `*.rhai` file under `dir` (recursively). Scripts that fail
    /// are reported in [`Scripts::errors`]; the others are loaded anyway.
    pub fn load(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let Loaded {
            registry,
            errors,
            sources,
            engine,
            tests,
        } = load(&dir);
        Self {
            dir,
            registry: Arc::new(registry),
            errors,
            sources,
            engine,
            tests,
        }
    }

    /// Loads the directory again. Node types whose script now fails keep
    /// their last working version, so that a typo does not break graphs.
    pub fn reload(&self) -> Self {
        let Loaded {
            mut registry,
            errors,
            mut sources,
            engine,
            tests,
        } = load(&self.dir);
        let failed: HashSet<&PathBuf> = errors.iter().map(|error| &error.path).collect();
        for node_type in self.registry.iter() {
            let kind = node_type.kind();
            let Some(path) = self.sources.get(kind) else {
                continue;
            };
            if failed.contains(path) && registry.get(kind).is_none() {
                registry
                    .insert(Arc::clone(node_type))
                    .expect("kind checked above");
                sources.insert(kind, path.clone());
            }
        }
        Self {
            dir: self.dir.clone(),
            registry: Arc::new(registry),
            errors,
            sources,
            engine,
            tests,
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub fn errors(&self) -> &[ScriptError] {
        &self.errors
    }

    /// Scripts defining `fn test()`, in path order. Scripts that do not
    /// compile have none (their error is in [`Scripts::errors`]).
    pub fn tests(&self) -> impl Iterator<Item = &Path> {
        self.tests.iter().map(|test| test.path.as_path())
    }

    /// Runs the `test()` function of every script, one after the other.
    ///
    /// Blocks while tests run (they may e.g. `sleep`): call it from a
    /// blocking thread in async code.
    pub fn run_tests(&self) -> Vec<TestResult> {
        self.tests
            .iter()
            .map(|test| {
                let result = self
                    .engine
                    .call_fn::<Dynamic>(&mut Scope::new(), &test.ast, "test", ())
                    .map(drop)
                    .map_err(|error| error.to_string());
                host::clear_html_cache();
                TestResult {
                    path: test.path.clone(),
                    result,
                }
            })
            .collect()
    }
}

pub(super) struct Loaded {
    pub(super) registry: Registry,
    pub(super) errors: Vec<ScriptError>,
    sources: HashMap<&'static str, PathBuf>,
    engine: Arc<Engine>,
    tests: Vec<ScriptTest>,
}

/// Every script is compiled first, then the types of all scripts are
/// declared, and finally the nodes are built, so that a node can use types
/// declared in any script.
pub(super) fn load(dir: &Path) -> Loaded {
    let mut errors = Vec::new();
    let mut error = |path: &Path, error: anyhow::Error| {
        errors.push(ScriptError {
            path: path.to_owned(),
            message: format!("{error:#}"),
        })
    };

    let files = script_files(dir).unwrap_or_else(|e| {
        error(dir, anyhow!(e).context("cannot read the scripts directory"));
        Vec::new()
    });
    let engine = Arc::new(host::engine(dir));

    let mut scripts = Vec::new();
    for path in files {
        match compile(&engine, dir, &path) {
            Ok(ast) => scripts.push((path, ast)),
            Err(e) => error(&path, e),
        }
    }
    let tests = scripts
        .iter()
        .filter(|(_, ast)| defines(ast, "test", 0))
        .map(|(path, ast)| ScriptTest {
            path: path.clone(),
            ast: Arc::clone(ast),
        })
        .collect();

    let mut types = Types::new();
    let mut failed = HashSet::new();
    for (path, ast) in &scripts {
        if defines(ast, "types", 0) {
            match declare_types(&engine, ast, &types) {
                Ok(declared) => types.extend(declared),
                Err(e) => {
                    error(path, e);
                    failed.insert(path);
                }
            }
        }
    }

    let mut registry = Registry::new();
    let mut sources = HashMap::new();
    for (path, ast) in &scripts {
        if failed.contains(path) || !defines(ast, "node", 0) {
            continue;
        }
        let node_type = build_node(&engine, ast, &types).and_then(|node_type| {
            let kind = node_type.kind();
            registry.insert(Arc::new(node_type))?;
            Ok(kind)
        });
        match node_type {
            Ok(kind) => {
                sources.insert(kind, path.clone());
            }
            Err(e) => error(path, e),
        }
    }

    Loaded {
        registry,
        errors,
        sources,
        engine,
        tests,
    }
}

/// `*.rhai` files under `dir`, sorted (this is the order of the node menus).
fn script_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rhai") {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

fn compile(engine: &Engine, dir: &Path, path: &Path) -> Result<Arc<AST>> {
    let script = std::fs::read_to_string(path).context("cannot read the script")?;
    let mut ast = engine.compile(&script).map_err(|e| anyhow!("{e}"))?;
    let source = path.strip_prefix(dir).unwrap_or(path);
    ast.set_source(source.to_string_lossy().replace('\\', "/"));
    Ok(Arc::new(ast))
}

fn defines(ast: &AST, name: &str, params: usize) -> bool {
    ast.iter_functions()
        .any(|function| function.name == name && function.params.len() == params)
}

fn call(engine: &Engine, ast: &AST, function: &str) -> Result<Dynamic> {
    engine
        .call_fn(&mut Scope::new(), ast, function, ())
        .map_err(|e| anyhow!("{e}"))
        .with_context(|| format!("`{function}()` failed"))
}

fn declare_types(engine: &Engine, ast: &Arc<AST>, existing: &Types) -> Result<Types> {
    let declarations = call(engine, ast, "types")?;
    let ty = declarations.type_name();
    let declarations = declarations
        .try_cast::<Array>()
        .with_context(|| format!("`types()` must return an array, not `{ty}`"))?;

    let mut declared = Types::new();
    for declaration in declarations {
        let record = RecordType::declare(declaration, ast)?;
        let name = record.name();
        ensure!(!is_builtin_type(name), "`{name}` is a built-in type");
        ensure!(
            !existing.contains_key(name) && !declared.contains_key(name),
            "type `{name}` is declared more than once"
        );
        declared.insert(name.to_owned(), Arc::new(record));
    }
    Ok(declared)
}

fn build_node(engine: &Arc<Engine>, ast: &Arc<AST>, types: &Types) -> Result<NodeType> {
    let declaration = NodeDeclaration::parse(call(engine, ast, "node")?, types)?;
    let inputs = declaration.inputs.len();
    ensure!(
        defines(ast, "run", inputs),
        "missing `fn run(..)` with one parameter per input ({inputs})"
    );

    let port_types =
        |ports: &[super::declaration::Port]| ports.iter().map(|port| port.port_type()).collect();
    NodeType::from_runner(
        declaration.info,
        port_types(&declaration.inputs),
        port_types(&declaration.outputs),
        ScriptNode::new(
            Arc::clone(engine),
            Arc::clone(ast),
            ast.source().unwrap_or_default().to_owned(),
            declaration.inputs,
            declaration.outputs,
        ),
    )
}
