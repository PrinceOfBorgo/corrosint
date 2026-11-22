//! Glue between `egui_snarl` storage and the core graph abstractions.

use {
    egui_snarl::{InPinId, NodeId, OutPinId, Snarl},
    osint_core::graph::{
        Graph, GraphView, NodeEvent, NodeInstance, NodeType, Pin, Registry, TypeChecker, Wire,
    },
    serde::{Deserialize, Serialize},
};

/// A node in the GUI: the persisted instance plus its last run status.
#[derive(Clone, Serialize, Deserialize)]
pub struct GuiNode {
    pub instance: NodeInstance,
    /// Size set with the resize grip; `None` fits the content.
    #[serde(default)]
    pub size: Option<[f32; 2]>,
    #[serde(skip)]
    pub status: Option<NodeEvent>,
}

impl GuiNode {
    pub fn new(node_type: &NodeType) -> Self {
        Self {
            instance: NodeInstance::new(node_type),
            size: None,
            status: None,
        }
    }
}

pub type GuiSnarl = Snarl<GuiNode>;

/// Read-only [`GraphView`] over a [`GuiSnarl`].
pub struct SnarlGraph<'a>(pub &'a GuiSnarl);

impl GraphView for SnarlGraph<'_> {
    type Id = NodeId;

    fn node(&self, id: NodeId) -> Option<&NodeInstance> {
        self.0.get_node(id).map(|node| &node.instance)
    }

    fn wires(&self) -> Vec<Wire<NodeId>> {
        self.0
            .wires()
            .map(|(from, to)| Wire {
                from: out_pin(from),
                to: in_pin(to),
            })
            .collect()
    }

    fn sources(&self, to: Pin<NodeId>) -> Vec<Pin<NodeId>> {
        self.0
            .in_pin(in_pin_id(to))
            .remotes
            .into_iter()
            .map(out_pin)
            .collect()
    }
}

pub fn out_pin(id: OutPinId) -> Pin<NodeId> {
    Pin::new(id.node, id.output)
}

pub fn in_pin(id: InPinId) -> Pin<NodeId> {
    Pin::new(id.node, id.input)
}

pub fn in_pin_id(pin: Pin<NodeId>) -> InPinId {
    InPinId {
        node: pin.node,
        input: pin.port,
    }
}

pub fn out_pin_id(pin: Pin<NodeId>) -> OutPinId {
    OutPinId {
        node: pin.node,
        output: pin.port,
    }
}

/// Owned copy of the graph, to be executed on a worker task.
pub fn snapshot(snarl: &GuiSnarl) -> Graph<NodeId> {
    Graph {
        nodes: snarl
            .nodes_ids_data()
            .map(|(id, node)| (id, node.value.instance.clone()))
            .collect(),
        wires: SnarlGraph(snarl).wires(),
    }
}

/// Removes wires that the type rules no longer allow.
pub fn prune(registry: &Registry, snarl: &mut GuiSnarl) {
    loop {
        let invalid = TypeChecker::new(registry, &SnarlGraph(snarl)).invalid_wires();
        if invalid.is_empty() {
            break;
        }
        for wire in invalid {
            snarl.disconnect(out_pin_id(wire.from), in_pin_id(wire.to));
        }
    }
}

/// The node types of the scripts shipped in the repository.
#[cfg(test)]
pub fn bundled_registry() -> std::sync::Arc<Registry> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts");
    let scripts = osint_core::script::Scripts::load(dir);
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());
    std::sync::Arc::clone(scripts.registry())
}
