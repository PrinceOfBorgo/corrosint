//! Headless people search: Pagine Bianche results, geocoded, logged and
//! plotted, using the same script nodes as the GUI.

use {
    anyhow::{Context as _, Result},
    corrosint_core::{
        graph::{Graph, NodeEvent, ParamValue, Pin, Registry, Wire, execute},
        script::{self, Scripts},
    },
    std::io::{self, Write},
};

fn clear_screen() {
    print!("\x1B[2J\x1B[1;1H");
}

fn prompt(label: &str) -> Result<String> {
    print!("{label}");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(line.trim_end().to_owned())
}

struct Builder<'a> {
    registry: &'a Registry,
    graph: Graph<usize>,
}

impl Builder<'_> {
    fn node(&mut self, kind: &str, params: &[(&str, ParamValue)]) -> Result<usize> {
        let mut instance = self
            .registry
            .instantiate(kind)
            .with_context(|| format!("unknown node kind `{kind}`"))?;
        for (name, value) in params {
            instance.params.insert((*name).to_owned(), value.clone());
        }
        let id = self.graph.nodes.len();
        self.graph.nodes.insert(id, instance);
        Ok(id)
    }

    fn wire(&mut self, from: usize, output: &str, to: usize, input: &str) -> Result<()> {
        let port = |id: usize, name: &str, outputs: bool| -> Result<usize> {
            let node_type = self.registry.get(&self.graph.nodes[&id].kind).unwrap();
            let ports = if outputs {
                node_type.outputs()
            } else {
                node_type.inputs()
            };
            ports
                .iter()
                .position(|port| port.name == name)
                .with_context(|| format!("`{}` has no port `{name}`", node_type.kind()))
        };
        let wire = Wire {
            from: Pin::new(from, port(from, output, true)?),
            to: Pin::new(to, port(to, input, false)?),
        };
        self.graph.wires.push(wire);
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let scripts = Scripts::load(script::default_dir());
    for error in scripts.errors() {
        eprintln!("script error: {error}");
    }
    let registry = scripts.registry();

    loop {
        clear_screen();
        let name = prompt("Enter the name: ")?;
        let location = prompt("Enter the location: ")?;

        let mut b = Builder {
            registry,
            graph: Graph::default(),
        };
        let name = b.node("text", &[("value", ParamValue::Text(name))])?;
        let location = b.node("text", &[("value", ParamValue::Text(location))])?;
        let people = b.node("pagine_bianche", &[])?;
        let client = b.node("google_client", &[])?;
        let locator = b.node("address_locator", &[])?;
        let log = b.node("log", &[])?;
        let plot = b.node("plot_markers", &[])?;
        b.wire(name, "text", people, "query")?;
        b.wire(location, "text", people, "location")?;
        b.wire(client, "client", locator, "client")?;
        b.wire(people, "results", locator, "addresses")?;
        b.wire(locator, "locations", log, "items")?;
        b.wire(locator, "locations", plot, "positions")?;

        execute(registry, &b.graph, &[log, plot], |id, event| {
            if let NodeEvent::Failed(error) = event {
                // Failures propagate downstream: only report where they start.
                if !error.starts_with("upstream") {
                    eprintln!("{}: {error}", b.graph.nodes[&id].name(registry));
                }
            }
        })
        .await;

        println!();
        let quit = prompt("Enter Q to quit or any other key to perform another search...")?;
        if quit.eq_ignore_ascii_case("q") {
            break;
        }
    }

    Ok(())
}
