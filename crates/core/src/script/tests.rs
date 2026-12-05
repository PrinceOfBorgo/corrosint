use {
    super::{Scripts, bundled_dir, host, record::RecordType},
    crate::{
        Address, Phone,
        graph::{Graph, NodeResult, ParamValue, Pin, Registry, Wire, execute},
    },
    rhai::{AST, Array, Dynamic, Engine, Map, Scope},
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
            "osint-scripts-{}-{}",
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
    let ports: Vec<_> = describe.inputs().iter().map(|port| port.ty.to_string()).collect();
    assert_eq!(ports, ["Integer", "Float", "Option<Text>", "Option<Bool>"]);

    let mut graph = Graph::default();
    for (id, kind) in ["names", "count", "describe_numbers", "names"].iter().enumerate() {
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
    assert_eq!(texts(&results.remove(&2).unwrap(), 0), ["n: i64 2, f64 1.0, true"]);

    // A list cannot set a parameter.
    graph.wires.push(wire((3, 0), (2, describe.param_input(0))));
    let error = format!("{:?}", execute(registry, &graph, &[2], |_, _| {}).await[&2]);
    assert!(error.contains("invalid connection to input `label`"), "{error}");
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

fn bundled_script(path: &str) -> (Engine, AST) {
    let dir = bundled_dir();
    let engine = host::engine(&dir);
    let ast = engine
        .compile(std::fs::read_to_string(dir.join(path)).unwrap())
        .unwrap();
    (engine, ast)
}

const ITEM: &str = r#"
    <div class="search-itm card-listing card-listing--element" data-id="1">
      <div class="search-itm__inner"><div class="search-itm__dx"><div class="search-itm__content">
        <div class="search-itm__info"><div>
          <a class="remove_blank_for_app" href="https://www.paginebianche.it/scheda/roma/mario-rossi.abc">
            <div class="search-itm__header">
              <h2 class="link-text link-text--large search-itm__rag">
                ROSSI   MARIO
              </h2>
            </div>
            <div class="search-itm__adr" data-nosnippet>
              <svg><path d="M10 13"/></svg>
              <div >
                VIA ROMA, 1 - 00100
                ROMA (RM)
              </div>
            </div>
          </a>
        </div></div>
      </div></div></div>
      <div class="search-itm__footer"><div class="search-itm__phone"><ul class="list-menu">
        <li class="list-menu-item"><span class="list-menu-item__inner search-itm__phone-item">06 1234567</span></li>
        <li class="list-menu-item"><span class="list-menu-item__inner search-itm__phone-item">333 7654321</span></li>
      </ul></div></div>
    </div>"#;

fn parse_page(engine: &Engine, ast: &AST, html: &str) -> (Vec<Map>, Dynamic) {
    let mut page: Map = engine
        .call_fn(&mut Scope::new(), ast, "parse_page", (html.to_owned(),))
        .unwrap();
    let items = page.remove("items").unwrap().cast::<Array>();
    let items = items.into_iter().map(|item| item.cast::<Map>()).collect();
    (items, page.remove("next").unwrap())
}

fn field(item: &Map, name: &str) -> String {
    item[name].to_string()
}

const BUSINESS: &str = r#"
    <div class="search-itm card-listing card-listing--element" data-id="2">
      <div class="search-itm__info"><div><a href="https://www.paginebianche.it/scheda/campi-bisenzio/farmacia-rossi_1">
        <div class="search-itm__header"><h2 class="search-itm__rag">
          <!-- title_with_icon --> Farmacia <span class="word-with-icon">Rossi<span class="icon-check"></span></span>
        </h2></div>
        <div class="search-itm__category" data-tr="listing-search-itm-cat">
          Farmacie
        </div>
        <div class="search-itm__adr"><div>Via Santo Stefano, 2 - 50013 Campi Bisenzio (FI)</div></div>
      </a></div></div>
      <ul><li><span class="list-menu-item__inner search-itm__phone-item">055 8954322</span></li></ul>
    </div>"#;

/// The library parsing the result pages of both sites.
const PAGINE: &str = "search/pagine.rhai";

#[test]
fn pagine_bianche_parses_search_results() {
    let (engine, ast) = bundled_script(PAGINE);
    let html = format!(
        r#"<html><body>{ITEM}<div class="search-itm"><h2 class="search-itm__rag">BIANCHI ANNA</h2></div>{BUSINESS}</body></html>"#
    );
    let (items, next) = parse_page(&engine, &ast, &html);

    assert_eq!(items.len(), 3);
    assert!(next.is_unit(), "last page");
    assert_eq!(field(&items[0], "name"), "ROSSI MARIO");
    assert_eq!(field(&items[0], "category"), "");
    assert_eq!(field(&items[0], "address"), "VIA ROMA, 1 - 00100 ROMA (RM)");
    assert_eq!(
        items[0]["phones"]
            .clone()
            .into_typed_array::<String>()
            .unwrap(),
        ["06 1234567", "333 7654321"]
    );
    assert_eq!(
        field(&items[0], "url"),
        "https://www.paginebianche.it/scheda/roma/mario-rossi.abc"
    );
    assert_eq!(field(&items[1], "name"), "BIANCHI ANNA");
    assert_eq!(field(&items[1], "address"), "");
    assert!(items[1]["url"].is_unit());
    assert_eq!(field(&items[2], "name"), "Farmacia Rossi");
    assert_eq!(field(&items[2], "category"), "Farmacie");

    // The record type computes the capabilities from the fields.
    let (engine, ast) = bundled_script("search/pagine_bianche.rhai");
    let types: Array = engine
        .call_fn(&mut Scope::new(), &ast, "types", ())
        .unwrap();
    let result_type = RecordType::declare(types[0].clone(), &Arc::new(ast)).unwrap();
    let first = result_type.make(&engine, items[0].clone()).unwrap();
    assert_eq!(
        first.display().unwrap(),
        "ROSSI MARIO\n\tVIA ROMA, 1 - 00100 ROMA (RM)\n\t06 1234567, 333 7654321"
    );
    assert_eq!(
        first.view::<dyn Address>().unwrap().address(),
        "VIA ROMA, 1 - 00100 ROMA (RM)"
    );
    assert_eq!(
        first.view::<dyn Phone>().unwrap().phones(),
        ["06 1234567", "333 7654321"]
    );
    let second = result_type.make(&engine, items[1].clone()).unwrap();
    assert_eq!(second.display().unwrap(), "BIANCHI ANNA\n\t");
    assert!(second.view::<dyn Phone>().unwrap().phones().is_empty());
    let business = result_type.make(&engine, items[2].clone()).unwrap();
    assert_eq!(
        business.display().unwrap(),
        "Farmacia Rossi\n\tFarmacie\n\tVia Santo Stefano, 2 - 50013 Campi Bisenzio (FI)\n\t055 8954322"
    );
}

#[test]
fn pagine_bianche_ignores_pages_without_results() {
    let (engine, ast) = bundled_script(PAGINE);
    let (items, next) = parse_page(
        &engine,
        &ast,
        "<html><body><div class='footer'></div></body></html>",
    );
    assert!(items.is_empty());
    assert!(next.is_unit());
}

#[test]
fn pagine_bianche_finds_the_next_page() {
    let (engine, ast) = bundled_script(PAGINE);
    // As served by the site, with HTML entities in the attribute.
    let html = format!(
        r#"<html><body>{ITEM}
        <div class="listing__showmore">
          <a class="chip next-page-btn" data-pageurl="/persone?qs&#x3D;rossi&amp;dv&#x3D;roma&amp;p&#x3D;2" href="">
            <span class="chip__label">Mostra altri risultati</span>
          </a>
        </div></body></html>"#
    );
    let (items, next) = parse_page(&engine, &ast, &html);

    assert_eq!(items.len(), 1);
    let next: String = engine
        .eval(&format!(
            r#"url_join("https://www.paginebianche.it", "{}")"#,
            next.into_string().unwrap()
        ))
        .unwrap();
    assert_eq!(
        next,
        "https://www.paginebianche.it/persone?qs=rossi&dv=roma&p=2"
    );
}

#[test]
fn pagine_bianche_builds_search_urls() {
    let (engine, ast) = bundled_script("search/pagine_bianche.rhai");
    let url = |mode: &str, query: &str, location: &str| {
        engine.call_fn::<String>(
            &mut Scope::new(),
            &ast,
            "search_url",
            (mode.to_owned(), query.to_owned(), location.to_owned()),
        )
    };
    assert_eq!(
        url("people", "rossi", "Campi Bisenzio (FI)").unwrap(),
        "/persone?qs=rossi&dv=Campi%20Bisenzio%20%28FI%29"
    );
    assert_eq!(
        url("businesses", "rossi", "").unwrap(),
        "/aziende?qs=rossi&dv="
    );
    // The location only applies to name searches.
    assert_eq!(
        url("phone", " 055 8954322 ", "Roma").unwrap(),
        "/cerca-da-numero?qs=055%208954322"
    );
    assert_eq!(
        url("address", "Via Santo Stefano, 2", "Roma").unwrap(),
        "/cerca-da-indirizzo?dv=Via%20Santo%20Stefano%2C%202"
    );
    assert!(url("phone", " ", "").is_err());
}

#[test]
fn pagine_gialle_builds_search_urls() {
    let (engine, ast) = bundled_script("search/pagine_gialle.rhai");
    let url = |what: &str, location: &str| {
        engine.call_fn::<String>(
            &mut Scope::new(),
            &ast,
            "search_url",
            (what.to_owned(), location.to_owned()),
        )
    };
    assert_eq!(
        url("rossi", "Campi Bisenzio (FI)").unwrap(),
        "/ricerca/rossi/Campi%20Bisenzio%20%28FI%29"
    );
    assert_eq!(url(" pizzeria ", " ").unwrap(), "/ricerca/pizzeria");
    assert!(url("", "Roma").is_err());

    // The site serves its next page URLs with raw spaces.
    let next: String = engine
        .eval(r#"url_join("https://www.paginegialle.it", "/ricerca/rossi/Campi Bisenzio (FI)/p-2")"#)
        .unwrap();
    assert_eq!(
        next,
        "https://www.paginegialle.it/ricerca/rossi/Campi%20Bisenzio%20(FI)/p-2"
    );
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
    graph.nodes.insert(2, registry.instantiate("choose").unwrap());
    graph.nodes.insert(3, registry.instantiate("other").unwrap());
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
