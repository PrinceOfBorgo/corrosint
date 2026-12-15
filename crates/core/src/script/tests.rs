use {
    super::{Scripts, bundled_dir, host},
    crate::{
        Address,
        graph::{Graph, NodeResult, ParamValue, Pin, Registry, Wire, execute},
    },
    std::{
        path::PathBuf,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    },
};

/// A scripts directory, deleted on drop.
struct TempScripts(PathBuf);

impl TempScripts {
    fn new(files: &[(&str, &str)]) -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "corrosint-scripts-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let scripts = Self(dir);
        for (name, script) in files {
            scripts.write(name, script);
        }
        scripts
    }

    fn write(&self, name: &str, script: &str) {
        std::fs::write(self.0.join(name), script).unwrap();
    }

    fn load(&self) -> Scripts {
        Scripts::load(&self.0)
    }
}

impl Drop for TempScripts {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `target` in a chain of nodes, each feeding the first input of the next.
async fn run_chain(registry: &Registry, kinds: &[&str]) -> NodeResult {
    let mut graph = Graph::default();
    for (id, kind) in kinds.iter().enumerate() {
        graph.nodes.insert(id, registry.instantiate(kind).unwrap());
        if id > 0 {
            graph.wires.push(Wire {
                from: Pin::new(id - 1, 0),
                to: Pin::new(id, 0),
            });
        }
    }
    let target = kinds.len() - 1;
    let mut results = execute(registry, &graph, &[target], |_, _| {}).await;
    results.remove(&target).unwrap()
}

fn texts(result: &NodeResult, output: usize) -> Vec<String> {
    result.as_ref().unwrap()[output]
        .values()
        .iter()
        .map(|value| value.display().unwrap())
        .collect()
}

#[test]
fn bundled_scripts_load_without_errors() {
    let scripts = Scripts::load(bundled_dir());
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());

    let mut kinds: Vec<_> = scripts.registry().iter().map(|t| t.kind()).collect();
    kinds.sort();
    assert_eq!(
        kinds,
        [
            "address_locator",
            "bool",
            "filter",
            "float",
            "google_client",
            "integer",
            "localities",
            "log",
            "pagine_bianche",
            "pagine_gialle",
            "plot_markers",
            "select",
            "text",
            "web_search"
        ]
    );
}

const PLACES: &str = r#"
fn types() {
    [#{
        name: "Place",
        display: |r| `${r.name} @ ${r.position.lat}`,
        address: |r| r.street,
        position: |r| r.position,
    }]
}

fn node() {
    #{
        kind: "places",
        inputs: ["names: [Text]"],
        outputs: ["places: [Place]", "count: Text"],
    }
}

fn run(names) {
    #{
        places: names.map(|n| #{ name: n, street: `via ${n}`, position: #{ lat: 1.5, lng: 2 } }),
        count: `${names.len()}`,
    }
}
"#;

const DESCRIBE: &str = r#"
fn node() {
    #{
        kind: "describe",
        inputs: ["places: [impl Position]", "note: Option<Text>"],
        outputs: ["lines: [Text]"],
        params: [#{ name: "prefix", value: ">" }],
    }
}

fn run(places, note) {
    report(`${places.len()} places`);
    places.map(|p| `${param("prefix")} ${p} | ${p.address()} | ${p.position().lng} | ${p.name} | ${p.type_name()} | ${note ?? "-"}`)
}
"#;

const NAMES: &str = r#"
fn node() { #{ kind: "names", outputs: ["names: [Text]"] } }
fn run() { ["a", "b"] }
"#;

#[tokio::test]
async fn scripts_produce_and_consume_records() {
    let dir = TempScripts::new(&[
        ("names.rhai", NAMES),
        ("places.rhai", PLACES),
        ("describe.rhai", DESCRIBE),
    ]);
    let scripts = dir.load();
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());
    let registry = scripts.registry();

    let places = run_chain(registry, &["names", "places"]).await;
    assert_eq!(texts(&places, 0), ["a @ 1.5", "b @ 1.5"]);
    assert_eq!(texts(&places, 1), ["2"]);
    let place = &places.as_ref().unwrap()[0].values()[0];
    assert_eq!(place.type_info().name(), "Place");
    assert_eq!(place.view::<dyn Address>().unwrap().address(), "via a");

    let lines = run_chain(registry, &["names", "places", "describe"]).await;
    assert_eq!(
        texts(&lines, 0),
        [
            "> a @ 1.5 | via a | 2.0 | a | Place | -",
            "> b @ 1.5 | via b | 2.0 | b | Place | -"
        ]
    );
}

const COUNT: &str = r#"
fn node() {
    #{
        kind: "count",
        inputs: ["names: [Text]"],
        outputs: ["count: Integer", "half: Float", "many: Bool"],
    }
}

fn run(names) {
    #{ count: names.len(), half: names.len() / 2, many: names.len() > 1 }
}
"#;

const DESCRIBE_NUMBERS: &str = r#"
fn node() {
    #{
        kind: "describe_numbers",
        inputs: ["count: Integer", "half: Float"],
        outputs: ["text: Text"],
        params: [#{ name: "label", value: "n" }, #{ name: "many", value: false }],
    }
}

fn run(count, half) {
    `${param("label")}: ${type_of(count)} ${count}, ${type_of(half)} ${half}, ${param("many")}`
}
"#;

#[tokio::test]
async fn built_in_values_and_wired_parameters_reach_scripts() {
    let dir = TempScripts::new(&[
        ("names.rhai", NAMES),
        ("count.rhai", COUNT),
        ("describe_numbers.rhai", DESCRIBE_NUMBERS),
    ]);
    let scripts = dir.load();
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());
    let registry = scripts.registry();
    let describe = registry.get("describe_numbers").unwrap();
    let ports: Vec<_> = describe
        .inputs()
        .iter()
        .map(|port| port.ty.to_string())
        .collect();
    assert_eq!(ports, ["Integer", "Float", "Option<Text>", "Option<Bool>"]);

    let mut graph = Graph::default();
    for (id, kind) in ["names", "count", "describe_numbers", "names"]
        .iter()
        .enumerate()
    {
        graph.nodes.insert(id, registry.instantiate(kind).unwrap());
    }
    let wire = |from: (usize, usize), to: (usize, usize)| Wire {
        from: Pin::new(from.0, from.1),
        to: Pin::new(to.0, to.1),
    };
    graph.wires = vec![
        wire((0, 0), (1, 0)),
        wire((1, 0), (2, 0)),
        wire((1, 1), (2, 1)),
        wire((1, 2), (2, describe.param_input(1))),
    ];
    let mut results = execute(registry, &graph, &[2], |_, _| {}).await;
    assert_eq!(
        texts(&results.remove(&2).unwrap(), 0),
        ["n: i64 2, f64 1.0, true"]
    );

    // A list cannot set a parameter.
    graph.wires.push(wire((3, 0), (2, describe.param_input(0))));
    let error = format!("{:?}", execute(registry, &graph, &[2], |_, _| {}).await[&2]);
    assert!(
        error.contains("invalid connection to input `label`"),
        "{error}"
    );
}

#[test]
fn broken_scripts_are_reported_and_the_others_still_load() {
    let dir = TempScripts::new(&[
        ("names.rhai", NAMES),
        ("syntax.rhai", "fn node( {"),
        (
            "unknown_type.rhai",
            r#"fn node() { #{ kind: "u", inputs: ["x: Nope"] } } fn run(x) {}"#,
        ),
        (
            "no_run.rhai",
            r#"fn node() { #{ kind: "n", inputs: ["x: Text"] } } fn run() {}"#,
        ),
        (
            "typo.rhai",
            r#"fn node() { #{ kind: "t", titel: "T" } } fn run() {}"#,
        ),
        (
            "twice.rhai",
            r#"fn node() { #{ kind: "names" } } fn run() {}"#,
        ),
        (
            "capability_output.rhai",
            r#"fn node() { #{ kind: "c", outputs: ["x: impl Address"] } } fn run() {}"#,
        ),
        (
            "clash.rhai",
            r#"fn node() { #{ kind: "p", inputs: ["x: Text"], params: [#{ name: "x", value: 1 }] } } fn run(x) {}"#,
        ),
        (
            "bad_choice.rhai",
            r#"fn node() { #{ kind: "b", params: [#{ name: "m", value: "z", choices: ["a"] }] } } fn run() {}"#,
        ),
        ("library.rhai", "fn helper() { 1 }"),
    ]);
    let scripts = dir.load();

    let kinds: Vec<_> = scripts.registry().iter().map(|t| t.kind()).collect();
    assert_eq!(kinds, ["names"]);

    let error = |file: &str| {
        scripts
            .errors()
            .iter()
            .find(|error| error.path.ends_with(file))
            .unwrap_or_else(|| panic!("no error for {file}"))
            .message
            .clone()
    };
    assert!(error("syntax.rhai").contains("line 1"));
    assert!(error("unknown_type.rhai").contains("unknown type `Nope`"));
    assert!(error("no_run.rhai").contains("fn run"));
    assert!(error("typo.rhai").contains("unknown field `titel`"));
    assert!(error("twice.rhai").contains("registered twice"));
    assert!(error("capability_output.rhai").contains("concrete or generic"));
    assert!(error("clash.rhai").contains("same name as an input"));
    assert!(error("bad_choice.rhai").contains("must be one of its `choices`"));
    assert_eq!(scripts.errors().len(), 8, "libraries are not errors");
}

#[test]
fn reloading_keeps_the_last_working_version_of_broken_scripts() {
    let dir = TempScripts::new(&[("names.rhai", NAMES), ("places.rhai", PLACES)]);
    let scripts = dir.load();
    let names = Arc::clone(scripts.registry().get("names").unwrap());

    dir.write("names.rhai", "fn node() { oops");
    std::fs::remove_file(dir.0.join("places.rhai")).unwrap();
    let reloaded = scripts.reload();

    assert_eq!(reloaded.errors().len(), 1);
    assert!(Arc::ptr_eq(
        reloaded.registry().get("names").unwrap(),
        &names
    ));
    assert!(
        reloaded.registry().get("places").is_none(),
        "deleted scripts are dropped"
    );

    dir.write("names.rhai", &NAMES.replace(r#"["a", "b"]"#, r#"["c"]"#));
    let fixed = reloaded.reload();
    assert!(fixed.errors().is_empty());
    assert!(!Arc::ptr_eq(fixed.registry().get("names").unwrap(), &names));
}

#[tokio::test]
async fn script_failures_name_the_script_and_the_line() {
    let dir = TempScripts::new(&[
        ("names.rhai", NAMES),
        (
            "fail.rhai",
            "fn node() { #{ kind: \"fail\", inputs: [\"x: [Text]\"] } }\nfn run(x) {\n    throw \"boom\";\n}",
        ),
        (
            "wrong_output.rhai",
            r#"fn node() { #{ kind: "wrong", outputs: ["x: Text"] } } fn run() { 42 }"#,
        ),
    ]);
    let scripts = dir.load();
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());

    let error = format!(
        "{:?}",
        run_chain(scripts.registry(), &["names", "fail"]).await
    );
    assert!(
        error.contains("fail.rhai") && error.contains("boom") && error.contains("line 3"),
        "{error}"
    );

    let error = format!("{:?}", run_chain(scripts.registry(), &["wrong"]).await);
    assert!(error.contains("output `x`: expected a string"), "{error}");
}

#[test]
fn bundled_script_tests_pass() {
    let scripts = Scripts::load(bundled_dir());
    let results = scripts.run_tests();
    let failures: Vec<_> = results
        .iter()
        .filter_map(|test| {
            let error = test.result.as_ref().err()?;
            Some(format!("{}:\n{error}", test.path.display()))
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));

    let tested: Vec<_> = results
        .iter()
        .map(|test| test.path.strip_prefix(scripts.dir()).unwrap().to_owned())
        .collect();
    for script in [
        "flow/filter.rhai",
        "flow/select.rhai",
        "google/address_locator.rhai",
        "google/google.rhai",
        "google/localities.rhai",
        "output/web_search.rhai",
        "search/pagine.rhai",
        "search/pagine_bianche.rhai",
        "search/pagine_gialle.rhai",
    ] {
        assert!(
            tested.contains(&PathBuf::from(script)),
            "{script} has no test"
        );
    }
}

#[test]
fn script_tests_run_and_report_their_failures() {
    let dir = TempScripts::new(&[
        ("names.rhai", NAMES),
        (
            "library.rhai",
            r#"fn double(x) { x * 2 } fn test() { assert_eq(double(2), 4); }"#,
        ),
        (
            "failing.rhai",
            "fn node() { #{ kind: \"failing\" } }\nfn run() {}\nfn test() {\n    assert_eq(1 + 1, 3, \"sum\");\n}",
        ),
        ("with_argument.rhai", "fn test(x) { throw \"not a test\"; }"),
        ("broken.rhai", "fn test() { oops"),
    ]);
    let scripts = dir.load();
    assert_eq!(scripts.errors().len(), 1, "{:#?}", scripts.errors());

    let results = scripts.run_tests();
    let names: Vec<_> = results
        .iter()
        .map(|test| test.path.file_name().unwrap().to_string_lossy())
        .collect();
    assert_eq!(names, ["failing.rhai", "library.rhai"]);
    assert_eq!(
        scripts.tests().collect::<Vec<_>>(),
        results
            .iter()
            .map(|test| test.path.as_path())
            .collect::<Vec<_>>()
    );

    let error = results[0].result.as_ref().unwrap_err();
    assert!(
        error.contains("assertion failed: sum") && error.contains("line 4"),
        "{error}"
    );
    assert!(results[1].result.is_ok());
}

const CONTACTS: &str = r#"
fn types() {
    [#{ name: "Contact", display: |r| r.name, phones: |r| r.numbers }]
}

fn node() {
    #{ kind: "contacts", inputs: ["names: [Text]"], outputs: ["contacts: [Contact]"] }
}

fn run(names) {
    names.map(|n| #{ name: n, numbers: if n == "a" { ["1", " ", "2"] } else { "3" } })
}
"#;

const DIAL: &str = r#"
fn node() {
    #{ kind: "dial", inputs: ["phones: [impl Phone]"], outputs: ["numbers: [Text]"] }
}

fn run(phones) {
    let numbers = [];
    for item in phones {
        numbers += item.phones();
    }
    numbers
}
"#;

#[tokio::test]
async fn texts_and_records_provide_phone_numbers() {
    let dir = TempScripts::new(&[
        ("names.rhai", NAMES),
        ("contacts.rhai", CONTACTS),
        ("dial.rhai", DIAL),
    ]);
    let scripts = dir.load();
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());
    let registry = scripts.registry();

    let from_records = run_chain(registry, &["names", "contacts", "dial"]).await;
    assert_eq!(texts(&from_records, 0), ["1", "2", "3"]);
    let from_texts = run_chain(registry, &["names", "dial"]).await;
    assert_eq!(texts(&from_texts, 0), ["a", "b"]);
}

const CHOOSE: &str = r#"
fn node() {
    #{ kind: "choose", outputs: ["mode: Text"], params: [#{ name: "mode", value: "a", choices: ["a", "b"] }] }
}
fn run() { param("mode") }
"#;

#[tokio::test]
async fn choice_parameters_only_take_their_choices() {
    let dir = TempScripts::new(&[
        ("choose.rhai", CHOOSE),
        (
            "other.rhai",
            r#"fn node() { #{ kind: "other", outputs: ["x: Text"] } } fn run() { "c" }"#,
        ),
    ]);
    let scripts = dir.load();
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());
    let registry = scripts.registry();
    let choose = registry.get("choose").unwrap();
    assert_eq!(choose.params()[0].choices, ["a", "b"]);

    let mut chosen = registry.instantiate("choose").unwrap();
    chosen
        .params
        .insert("mode".to_owned(), ParamValue::Text("b".to_owned()));
    // Saved before the choices changed.
    let mut stale = chosen.clone();
    stale
        .params
        .insert("mode".to_owned(), ParamValue::Text("old".to_owned()));
    let mut graph = Graph::default();
    graph.nodes.insert(0, chosen);
    graph.nodes.insert(1, stale);
    graph
        .nodes
        .insert(2, registry.instantiate("choose").unwrap());
    graph
        .nodes
        .insert(3, registry.instantiate("other").unwrap());
    graph.wires.push(Wire {
        from: Pin::new(3, 0),
        to: Pin::new(2, choose.param_input(0)),
    });

    let results = execute(registry, &graph, &[0, 1, 2], |_, _| {}).await;
    assert_eq!(texts(&results[&0], 0), ["b"]);
    assert_eq!(texts(&results[&1], 0), ["a"]);
    let error = format!("{:?}", results[&2]);
    assert!(error.contains("is not one of"), "{error}");
}

/// The error of `script`, run by an engine for the scripts in `dir` (`None`
/// if it succeeds).
fn eval_error(dir: &TempScripts, script: &str) -> Option<String> {
    host::engine(&dir.0)
        .run(script)
        .err()
        .map(|error| error.to_string())
}

#[test]
fn assertions_report_what_failed() {
    let dir = TempScripts::new(&[]);
    let passes = r#"
        assert(true);
        assert(1 < 2, "ordered");
        assert_eq([1, "a", #{ b: [2.5] }], [1, "a", #{ b: [2.5] }]);
        assert_eq((), ());
    "#;
    assert_eq!(eval_error(&dir, passes), None);

    let error = eval_error(&dir, r#"assert(1 > 2, "not ordered")"#).unwrap();
    assert!(error.contains("assertion failed: not ordered"), "{error}");

    let error = eval_error(&dir, "\n\nassert_eq([1, 2], [1, 3], \"items\")").unwrap();
    assert!(error.contains("assertion failed: items"), "{error}");
    assert!(
        error.contains("actual:   [1, 2]") && error.contains("expected: [1, 3]"),
        "{error}"
    );
    assert!(error.contains("line 3"), "{error}");

    let error = eval_error(&dir, r#"assert_eq(1, "1")"#).unwrap();
    assert!(
        error.contains("(i64)") && error.contains("(string)"),
        "{error}"
    );
}

#[test]
fn read_file_only_reads_inside_the_scripts_directory() {
    let dir = TempScripts::new(&[("top.txt", "top")]);
    std::fs::create_dir_all(dir.0.join("search/fixtures")).unwrap();
    dir.write("search/fixtures/page.html", "<p>page</p>");
    let outside = TempScripts::new(&[("secret.txt", "secret")]);

    let reads = r#"
        assert_eq(read_file("top.txt"), "top");
        assert_eq(read_file("search/fixtures/page.html"), "<p>page</p>");
    "#;
    assert_eq!(eval_error(&dir, reads), None);

    let escapes = [
        format!(
            "../{}/secret.txt",
            outside.0.file_name().unwrap().to_string_lossy()
        ),
        outside
            .0
            .join("secret.txt")
            .to_string_lossy()
            .replace('\\', "/"),
        "search/../top.txt".into(),
        String::new(),
    ];
    for path in escapes {
        let error = eval_error(&dir, &format!("read_file({path:?})")).unwrap();
        assert!(
            error.contains("relative to the scripts directory"),
            "{path}: {error}"
        );
    }

    let error = eval_error(&dir, r#"read_file("missing.txt")"#).unwrap();
    assert!(error.contains("cannot read `missing.txt`"), "{error}");
}
