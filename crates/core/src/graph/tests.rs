use {
    super::*,
    crate::{data_type, script},
    anyhow::Result,
    std::{fmt::Display, sync::Arc},
};

struct Opaque;
data_type!(Opaque => "Opaque");

struct MakeOpaque;

impl Node for MakeOpaque {
    const INFO: NodeInfo = NodeInfo::new("make_opaque", "Make opaque").outputs(&["out"]);
    type Inputs = ();
    type Outputs = (One<Opaque>,);

    async fn run(&self, (): InputsOf<Self>, _: &Context) -> Result<OutputsOf<Self>> {
        Ok((Opaque,))
    }
}

struct Upper;

impl Node for Upper {
    const INFO: NodeInfo = NodeInfo::new("upper", "Upper")
        .inputs(&["items"])
        .outputs(&["upper"]);
    type Inputs = (Many<dyn Display>,);
    type Outputs = (Many<String>,);

    async fn run(&self, (items,): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        ctx.report(format!("{} items", items.len()));
        Ok((items.iter().map(|i| i.to_string().to_uppercase()).collect(),))
    }
}

struct MinusOne;

impl Node for MinusOne {
    const INFO: NodeInfo = NodeInfo::new("minus_one", "Minus one").outputs(&["n"]);
    type Inputs = ();
    type Outputs = (One<i64>,);

    async fn run(&self, (): InputsOf<Self>, _: &Context) -> Result<OutputsOf<Self>> {
        Ok((-1,))
    }
}

fn registry() -> Registry {
    let mut registry = script::bundled_registry();
    registry.register(MakeOpaque).register(Upper).register(MinusOne);
    registry
}

struct Builder<'a> {
    registry: &'a Registry,
    graph: Graph<u32>,
}

impl<'a> Builder<'a> {
    fn new(registry: &'a Registry) -> Self {
        Self {
            registry,
            graph: Graph::default(),
        }
    }

    fn node(&mut self, id: u32, kind: &str) -> u32 {
        let instance = self.registry.instantiate(kind).unwrap();
        self.graph.nodes.insert(id, instance);
        id
    }

    fn param(&mut self, id: u32, name: &str, value: ParamValue) {
        let node = self.graph.nodes.get_mut(&id).unwrap();
        node.params.insert(name.to_owned(), value);
    }

    fn can_connect(&self, from: (u32, usize), to: (u32, usize)) -> bool {
        TypeChecker::new(self.registry, &self.graph)
            .can_connect(Pin::new(from.0, from.1), Pin::new(to.0, to.1))
    }

    fn wire(&mut self, from: (u32, usize), to: (u32, usize)) -> Wire<u32> {
        let wire = Wire {
            from: Pin::new(from.0, from.1),
            to: Pin::new(to.0, to.1),
        };
        self.graph.wires.push(wire);
        wire
    }

    fn invalid(&self) -> Vec<Wire<u32>> {
        TypeChecker::new(self.registry, &self.graph).invalid_wires()
    }
}

#[test]
fn ports_are_derived_from_the_node_signature() {
    let registry = registry();
    let locator = registry.get("address_locator").unwrap();

    let [client, addresses] = locator.inputs() else {
        panic!("expected two inputs");
    };
    assert_eq!(client.name, "client");
    assert!(
        matches!(client.ty.item, ItemType::Concrete(ty) if ty.name() == "Google Maps client"),
        "declared by a script"
    );
    assert_eq!(addresses.ty.cardinality, Cardinality::Many);
    assert_eq!(
        addresses.ty.item,
        ItemType::Capability(CapabilityInfo::of::<dyn crate::Address>())
    );
    assert!(registry.get("log").unwrap().is_sink());
}

#[test]
fn connections_follow_types_capabilities_and_cardinality() {
    let registry = registry();
    let mut g = Builder::new(&registry);
    let text = g.node(1, "text");
    let pagine = g.node(2, "pagine_bianche");
    let locator = g.node(3, "address_locator");
    let log = g.node(4, "log");
    let opaque = g.node(5, "make_opaque");
    let client = g.node(6, "google_client");

    // Exact type, capability, and One -> Many lifting.
    assert!(g.can_connect((text, 0), (pagine, 0)));
    assert!(g.can_connect((text, 0), (locator, 1)));
    assert!(g.can_connect((pagine, 0), (locator, 1)));
    assert!(g.can_connect((client, 0), (locator, 0)));
    // Many -> One is rejected.
    assert!(!g.can_connect((pagine, 0), (pagine, 0)));
    assert!(!g.can_connect((locator, 0), (pagine, 1)));
    // Missing capability / wrong type.
    assert!(!g.can_connect((opaque, 0), (log, 0)));
    assert!(!g.can_connect((client, 0), (locator, 1)));
    assert!(!g.can_connect((text, 0), (locator, 0)));
}

#[test]
fn generic_nodes_take_the_type_of_their_inputs() {
    let registry = registry();
    let mut g = Builder::new(&registry);
    let text = g.node(1, "text");
    let select = g.node(2, "select");
    let pagine = g.node(3, "pagine_bianche");
    let locator = g.node(4, "address_locator");

    // Unbound generic output: allowed, checked once bound.
    assert!(g.can_connect((select, 0), (locator, 0)));

    g.wire((text, 0), (select, 0));
    let checker = TypeChecker::new(&registry, &g.graph);
    assert_eq!(
        checker.output_type(Pin::new(select, 0)).unwrap().ty,
        Some(TypeInfo::of::<String>())
    );
    assert!(g.can_connect((select, 0), (pagine, 0)));
    assert!(!g.can_connect((select, 0), (locator, 0)));

    // A second generic input wire must agree with the binding.
    let opaque = g.node(5, "make_opaque");
    assert!(!g.can_connect((opaque, 0), (select, 0)));
}

#[test]
fn rebinding_a_generic_invalidates_downstream_wires() {
    let registry = registry();
    let mut g = Builder::new(&registry);
    let text = g.node(1, "text");
    let select = g.node(2, "select");
    let pagine = g.node(3, "pagine_bianche");
    let opaque = g.node(4, "make_opaque");

    let input = g.wire((text, 0), (select, 0));
    let output = g.wire((select, 0), (pagine, 0));
    assert!(g.invalid().is_empty());

    g.graph.wires.retain(|w| *w != input);
    assert!(g.invalid().is_empty(), "unbound generics stay connected");

    g.wire((opaque, 0), (select, 0));
    assert_eq!(g.invalid(), vec![output]);
}

#[test]
fn cycles_and_duplicate_single_inputs_are_rejected() {
    let registry = registry();
    let mut g = Builder::new(&registry);
    let a = g.node(1, "select");
    let b = g.node(2, "select");
    let text = g.node(3, "text");
    let other = g.node(4, "text");
    let pagine = g.node(5, "pagine_bianche");

    g.wire((a, 0), (b, 0));
    assert!(!g.can_connect((b, 0), (a, 0)));
    assert!(!g.can_connect((a, 0), (a, 0)));

    g.wire((text, 0), (pagine, 0));
    // Replacing the wire of a single input is allowed...
    assert!(g.can_connect((other, 0), (pagine, 0)));
    // ...but two wires on it are not.
    let extra = g.wire((other, 0), (pagine, 0));
    assert_eq!(g.invalid(), vec![extra]);
}

#[test]
fn dropped_wire_menus_find_matching_ports() {
    let registry = registry();
    let text_out = OutputType::unbound(registry.get("text").unwrap().outputs()[0].ty);

    assert_eq!(
        compatible_input(registry.get("address_locator").unwrap(), text_out),
        Some(1)
    );
    assert_eq!(compatible_input(registry.get("localities").unwrap(), text_out), None);

    let log_in = registry.get("log").unwrap().inputs()[0].ty;
    assert_eq!(compatible_output(registry.get("text").unwrap(), log_in, None), Some(0));
    assert_eq!(compatible_output(registry.get("google_client").unwrap(), log_in, None), None);
    assert_eq!(compatible_output(registry.get("select").unwrap(), log_in, None), Some(0));
}

#[test]
fn values_are_viewed_through_capabilities() {
    let text = Value::new(String::from("Via di Prova 1"));
    let address = text.view::<dyn crate::Address>().unwrap();
    assert_eq!(address.address(), "Via di Prova 1");
    assert_eq!(text.display().as_deref(), Some("Via di Prova 1"));
    assert!(Value::new(Opaque).view::<dyn Display>().is_none());
    assert_eq!(text.downcast::<String>().as_deref().map(String::as_str), Some("Via di Prova 1"));
}

#[tokio::test]
async fn wired_parameters_replace_the_node_values() {
    let registry = registry();
    let select_type = registry.get("select").unwrap();
    let index = select_type.param_input(0);
    assert_eq!(select_type.inputs()[index].name, "index");
    assert_eq!(select_type.inputs()[index].ty.to_string(), "Option<Integer>");
    assert_eq!(select_type.input_param(index).unwrap().name, "index");
    assert!(select_type.input_param(0).is_none());

    let mut g = Builder::new(&registry);
    let hello = g.node(1, "text");
    let world = g.node(2, "text");
    let select = g.node(3, "select");
    let minus_one = g.node(4, "minus_one");
    g.param(hello, "value", ParamValue::Text("hello".into()));
    g.param(world, "value", ParamValue::Text("world".into()));
    g.wire((hello, 0), (select, 0));
    g.wire((world, 0), (select, 0));
    assert!(!g.can_connect((hello, 0), (select, index)), "Text into an Integer parameter");
    g.wire((minus_one, 0), (select, index));

    let results = execute(&registry, &g.graph, &[select], |_, _| {}).await;
    let selected = results[&select].as_ref().unwrap()[0].values()[0].downcast::<String>();
    assert_eq!(selected, Some(Arc::new(String::from("world"))));
}

#[tokio::test]
async fn direct_input_values_are_used_until_a_wire_is_connected() {
    let registry = registry();
    let mut g = Builder::new(&registry);
    let upper = g.node(1, "upper");
    g.graph.nodes.get_mut(&upper).unwrap().input_values.insert(
        "items".to_owned(),
        ParamValue::Text("inline".to_owned()),
    );

    let results = execute(&registry, &g.graph, &[upper], |_, _| {}).await;
    let output = results[&upper].as_ref().unwrap()[0].values()[0].downcast::<String>();
    assert_eq!(output, Some(Arc::new(String::from("INLINE"))));

    let text = g.node(2, "text");
    g.param(text, "value", ParamValue::Text("wired".to_owned()));
    g.wire((text, 0), (upper, 0));
    let results = execute(&registry, &g.graph, &[upper], |_, _| {}).await;
    let output = results[&upper].as_ref().unwrap()[0].values()[0].downcast::<String>();
    assert_eq!(output, Some(Arc::new(String::from("WIRED"))));

    g.graph.wires.clear();
    g.graph.nodes.get_mut(&upper).unwrap().input_values.insert(
        "items".to_owned(),
        ParamValue::Text(String::new()),
    );
    let results = execute(&registry, &g.graph, &[upper], |_, _| {}).await;
    let output = results[&upper].as_ref().unwrap()[0].values()[0].downcast::<String>();
    assert_eq!(output, Some(Arc::new(String::new())));
}

#[tokio::test]
async fn execution_runs_dependencies_and_propagates_failures() {
    let registry = registry();
    let mut g = Builder::new(&registry);
    let hello = g.node(1, "text");
    let world = g.node(2, "text");
    let upper = g.node(3, "upper");
    let last = g.node(4, "select");
    let missing = g.node(5, "select");
    let after_missing = g.node(6, "upper");
    g.param(hello, "value", ParamValue::Text("hello".into()));
    g.param(world, "value", ParamValue::Text("world".into()));
    g.param(last, "index", ParamValue::Integer(-1));
    g.param(missing, "index", ParamValue::Integer(5));
    g.graph.nodes.get_mut(&missing).unwrap().set_label("  Sixth item ");
    g.wire((hello, 0), (upper, 0));
    g.wire((world, 0), (upper, 0));
    g.wire((upper, 0), (last, 0));
    g.wire((upper, 0), (missing, 0));
    g.wire((missing, 0), (after_missing, 0));

    let mut events = Vec::new();
    let results = execute(&registry, &g.graph, &[last, after_missing], |id, event| {
        events.push((id, event))
    })
    .await;

    let selected = results[&last].as_ref().unwrap()[0].values()[0].downcast::<String>();
    assert_eq!(selected, Some(Arc::new(String::from("WORLD"))));
    assert!(results[&missing].as_ref().unwrap_err().contains("out of range"));
    assert_eq!(
        results[&after_missing].as_ref().unwrap_err(),
        "upstream `Sixth item` of `items` failed"
    );

    let upper_reports = events.iter().find_map(|(id, event)| match event {
        NodeEvent::Finished { reports, outputs } if *id == upper => Some((reports, outputs)),
        _ => None,
    });
    let (reports, outputs) = upper_reports.unwrap();
    assert_eq!(reports, &vec![String::from("2 items")]);
    assert_eq!(outputs[0].items, vec!["HELLO", "WORLD"]);
    assert_eq!(
        events.iter().filter(|(id, _)| *id == upper).count(),
        2,
        "shared dependencies run once"
    );
}
