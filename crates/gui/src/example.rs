//! Example graph shown on first start (and from *File → Load example*).

use {
    crate::graph::{GuiNode, GuiSnarl, connect},
    anyhow::{ensure, Context as _, Result},
    egui::pos2,
    egui_snarl::{InPinId, NodeId, OutPinId, Snarl},
    corrosint_core::graph::{ParamValue, Registry},
};

/// People search on Pagine Bianche, geocoded and plotted, plus the cities
/// around the first result.
pub fn example_graph(registry: &Registry) -> Result<GuiSnarl> {
    let mut b = Builder {
        registry,
        snarl: Snarl::new(),
    };

    let name = b.node("text", 0.0, 0.0, &[("value", text(""))])?;
    let location = b.node("text", 0.0, 140.0, &[("value", text(""))])?;
    b.snarl[name].instance.set_label("Name");
    b.snarl[location].instance.set_label("Location");
    let client = b.node("google_client", 0.0, 300.0, &[])?;
    let people = b.node("pagine_bianche", 300.0, 40.0, &[])?;
    let log_people = b.node("log", 600.0, -120.0, &[])?;
    let locator = b.node("address_locator", 600.0, 120.0, &[])?;
    let plot = b.node("plot_markers", 900.0, 40.0, &[])?;
    let first = b.node("select", 900.0, 200.0, &[("index", ParamValue::Integer(0))])?;
    let localities = b.node(
        "localities",
        1180.0,
        260.0,
        &[
            ("min_radius_km", ParamValue::Number(0.0)),
            ("max_radius_km", ParamValue::Number(10.0)),
        ],
    )?;
    let log_localities = b.node("log", 1500.0, 260.0, &[])?;

    b.wire(name, "text", people, "query")?;
    b.wire(location, "text", people, "location")?;
    b.wire(people, "results", log_people, "items")?;
    b.wire(client, "client", locator, "client")?;
    b.wire(people, "results", locator, "addresses")?;
    b.wire(locator, "locations", plot, "positions")?;
    b.wire(locator, "locations", first, "items")?;
    b.wire(client, "client", localities, "client")?;
    b.wire(first, "item", localities, "center")?;
    b.wire(localities, "localities", log_localities, "items")?;

    Ok(b.snarl)
}

fn text(value: &str) -> ParamValue {
    ParamValue::Text(value.to_owned())
}

struct Builder<'a> {
    registry: &'a Registry,
    snarl: GuiSnarl,
}

impl Builder<'_> {
    fn node(
        &mut self,
        kind: &str,
        x: f32,
        y: f32,
        params: &[(&str, ParamValue)],
    ) -> Result<NodeId> {
        let node_type = self
            .registry
            .get(kind)
            .with_context(|| format!("unknown node kind `{kind}`"))?;
        let mut node = GuiNode::new(node_type);
        for (name, value) in params {
            ensure!(
                node_type.params().iter().any(|spec| spec.name == *name),
                "`{kind}` has no parameter `{name}`"
            );
            node.instance
                .params
                .insert((*name).to_owned(), value.clone());
        }
        Ok(self.snarl.insert_node(pos2(x, y), node))
    }

    fn wire(&mut self, from: NodeId, output: &str, to: NodeId, input: &str) -> Result<()> {
        let port = |node: NodeId, name: &str, outputs: bool| -> Result<usize> {
            let node_type = self
                .registry
                .get(&self.snarl[node].instance.kind)
                .context("unknown node")?;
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
        let output = port(from, output, true)?;
        let input = port(to, input, false)?;
        let input = self.snarl[to].input_pin(input).context("missing input pin")?;

        let connected = connect(
            self.registry,
            &mut self.snarl,
            OutPinId { node: from, output },
            InPinId { node: to, input },
        );
        ensure!(connected, "the example wires an incompatible connection");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use {
        super::*,
        crate::graph::{SnarlGraph, bundled_registry},
        corrosint_core::graph::TypeChecker,
    };

    #[test]
    fn example_graph_is_valid() {
        let registry = bundled_registry();
        let snarl = example_graph(&registry).unwrap();

        assert_eq!(snarl.nodes().count(), 10);
        assert_eq!(snarl.wires().count(), 10);
        assert!(TypeChecker::new(&registry, &SnarlGraph(&snarl))
            .invalid_wires()
            .is_empty());
    }
}
