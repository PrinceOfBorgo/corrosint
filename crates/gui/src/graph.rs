//! Glue between `egui_snarl` storage and the core graph abstractions.
//!
//! Snarl input pins are not the node's input ports: a `Many` input gets one
//! pin per wire, in the order its values are concatenated, followed by an
//! empty pin to append more. [`GuiNode`] keeps track of which port each pin
//! belongs to.

use {
    egui_snarl::{InPinId, NodeId, OutPinId, Snarl},
    corrosint_core::graph::{
        Cardinality, Graph, GraphView, NodeEvent, NodeInstance, NodeType, Pin, Registry,
        TypeChecker, Wire,
    },
    serde::{Deserialize, Serialize},
    std::collections::HashSet,
};

/// A node in the GUI: the persisted instance plus its last run status.
#[derive(Clone, Serialize, Deserialize)]
pub struct GuiNode {
    pub instance: NodeInstance,
    /// Size set with the resize grip; `None` fits the content.
    #[serde(default)]
    pub size: Option<[f32; 2]>,
    /// Input port of each input pin. Empty in graphs saved before `Many`
    /// inputs had a pin per wire: pin `i` was port `i`.
    #[serde(default)]
    input_pins: Vec<usize>,
    #[serde(skip)]
    pub status: Option<NodeEvent>,
}

/// What an input pin shows: the `index`-th of the `count` pins of input `port`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InputSlot {
    pub port: usize,
    pub index: usize,
    pub count: usize,
}

impl GuiNode {
    pub fn new(node_type: &NodeType) -> Self {
        let (input_pins, _) = pin_layout(node_type, vec![Vec::new(); node_type.inputs().len()]);
        Self {
            instance: NodeInstance::new(node_type),
            size: None,
            input_pins,
            status: None,
        }
    }

    pub fn input_count(&self) -> usize {
        self.input_pins.len()
    }

    pub fn input_slot(&self, pin: usize) -> Option<InputSlot> {
        let port = *self.input_pins.get(pin)?;
        let same_port = |pins: &[usize]| pins.iter().filter(|&&p| p == port).count();
        Some(InputSlot {
            port,
            index: same_port(&self.input_pins[..pin]),
            count: same_port(&self.input_pins),
        })
    }

    /// Pin receiving new wires into `port`: the empty last one of `Many` inputs.
    pub fn input_pin(&self, port: usize) -> Option<usize> {
        self.input_pins.iter().rposition(|&p| p == port)
    }

    fn pin_port(&self, pin: usize) -> Option<usize> {
        if self.input_pins.is_empty() {
            Some(pin)
        } else {
            self.input_pins.get(pin).copied()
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

    /// Sorted by input pin, so that `Many` inputs get their values in pin order.
    fn wires(&self) -> Vec<Wire<NodeId>> {
        let mut wires: Vec<_> = self.0.wires().collect();
        wires.sort_by_key(|&(from, to)| (to, from));
        wires
            .into_iter()
            .filter_map(|(from, to)| {
                Some(Wire {
                    from: out_pin(from),
                    to: in_pin(self.0, to)?,
                })
            })
            .collect()
    }

    fn sources(&self, to: Pin<NodeId>) -> Vec<Pin<NodeId>> {
        let Some(node) = self.0.get_node(to.node) else {
            return Vec::new();
        };
        node.input_pins
            .iter()
            .enumerate()
            .filter(|&(_, &port)| port == to.port)
            .flat_map(|(input, _)| {
                let mut remotes = self
                    .0
                    .in_pin(InPinId {
                        node: to.node,
                        input,
                    })
                    .remotes;
                remotes.sort();
                remotes
            })
            .map(out_pin)
            .collect()
    }
}

pub fn out_pin(id: OutPinId) -> Pin<NodeId> {
    Pin::new(id.node, id.output)
}

/// Input port of a pin.
pub fn in_pin(snarl: &GuiSnarl, id: InPinId) -> Option<Pin<NodeId>> {
    let port = *snarl.get_node(id.node)?.input_pins.get(id.input)?;
    Some(Pin::new(id.node, port))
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

/// Wires `from` into the input pin `to` if the signatures allow it.
/// Single-value inputs replace their wire. `Many` inputs get the new wire at
/// the position of `to` (moving it there if `from` was already wired in).
pub fn connect(registry: &Registry, snarl: &mut GuiSnarl, from: OutPinId, to: InPinId) -> bool {
    let Some(slot) = snarl
        .get_node(to.node)
        .and_then(|node| node.input_slot(to.input))
    else {
        return false;
    };
    let Some(node_type) = registry.get(&snarl[to.node].instance.kind) else {
        return false;
    };
    let allowed = TypeChecker::new(registry, &SnarlGraph(snarl))
        .can_connect(out_pin(from), Pin::new(to.node, slot.port));
    let Some(port) = node_type.inputs().get(slot.port).filter(|_| allowed) else {
        return false;
    };

    let mut sources = port_sources(snarl, to.node, node_type);
    let wired = &mut sources[slot.port];
    if port.ty.cardinality == Cardinality::Many {
        let mut index = slot.index;
        if let Some(old) = wired.iter().position(|&source| source == from) {
            wired.remove(old);
            if old < index {
                index -= 1;
            }
        }
        wired.insert(index.min(wired.len()), from);
    } else {
        *wired = vec![from];
    }
    set_port_sources(snarl, to.node, node_type, sources);
    prune(registry, snarl);
    true
}

/// Removes wires that the type rules no longer allow and lays out the input pins.
pub fn prune(registry: &Registry, snarl: &mut GuiSnarl) {
    layout_inputs(registry, snarl);
    loop {
        let invalid: HashSet<_> = TypeChecker::new(registry, &SnarlGraph(snarl))
            .invalid_wires()
            .into_iter()
            .collect();
        if invalid.is_empty() {
            break;
        }
        let doomed: Vec<_> = snarl
            .wires()
            .filter(|&(from, to)| {
                in_pin(snarl, to).is_some_and(|to| {
                    invalid.contains(&Wire {
                        from: out_pin(from),
                        to,
                    })
                })
            })
            .collect();
        for (from, to) in doomed {
            snarl.disconnect(from, to);
        }
    }
    layout_inputs(registry, snarl);
}

/// Gives each wire into a `Many` input its own pin, followed by an empty one,
/// and removes the pins whose wire is gone.
pub fn layout_inputs(registry: &Registry, snarl: &mut GuiSnarl) {
    let nodes: Vec<_> = snarl.node_ids().map(|(id, _)| id).collect();
    for node in nodes {
        if let Some(node_type) = registry.get(&snarl[node].instance.kind) {
            let sources = port_sources(snarl, node, node_type);
            set_port_sources(snarl, node, node_type, sources);
        }
    }
}

/// Sources wired into each input port of `node`, in pin order.
fn port_sources(snarl: &GuiSnarl, node: NodeId, node_type: &NodeType) -> Vec<Vec<OutPinId>> {
    let mut wires: Vec<_> = snarl.wires().filter(|(_, to)| to.node == node).collect();
    wires.sort_by_key(|&(from, to)| (to, from));
    let mut sources = vec![Vec::new(); node_type.inputs().len()];
    for (from, to) in wires {
        if let Some(wired) = snarl[node]
            .pin_port(to.input)
            .and_then(|port| sources.get_mut(port))
        {
            wired.push(from);
        }
    }
    sources
}

/// Input pins of a node with `sources` wired into its ports, and the pin of
/// each wire.
fn pin_layout(
    node_type: &NodeType,
    sources: Vec<Vec<OutPinId>>,
) -> (Vec<usize>, Vec<(OutPinId, usize)>) {
    let mut pins = Vec::new();
    let mut wires = Vec::new();
    for (port, (spec, wired)) in node_type.inputs().iter().zip(sources).enumerate() {
        let many = spec.ty.cardinality == Cardinality::Many;
        for from in wired {
            wires.push((from, pins.len()));
            if many {
                pins.push(port);
            }
        }
        pins.push(port);
    }
    (pins, wires)
}

fn set_port_sources(
    snarl: &mut GuiSnarl,
    node: NodeId,
    node_type: &NodeType,
    sources: Vec<Vec<OutPinId>>,
) {
    let (pins, wires) = pin_layout(node_type, sources);
    let new: HashSet<_> = wires
        .into_iter()
        .map(|(from, input)| (from, InPinId { node, input }))
        .collect();
    let old: Vec<_> = snarl.wires().filter(|(_, to)| to.node == node).collect();
    if pins == snarl[node].input_pins
        && old.len() == new.len()
        && old.iter().all(|wire| new.contains(wire))
    {
        return;
    }
    for (from, to) in old {
        snarl.disconnect(from, to);
    }
    for (from, to) in new {
        snarl.connect(from, to);
    }
    snarl[node].input_pins = pins;
}

/// The node types of the scripts shipped in the repository.
#[cfg(test)]
pub fn bundled_registry() -> std::sync::Arc<Registry> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts");
    let scripts = corrosint_core::script::Scripts::load(dir);
    assert!(scripts.errors().is_empty(), "{:#?}", scripts.errors());
    std::sync::Arc::clone(scripts.registry())
}
#[cfg(test)]
mod tests {
    use {super::*, egui::pos2};

    struct Fixture {
        registry: std::sync::Arc<Registry>,
        snarl: GuiSnarl,
        log: NodeId,
        texts: Vec<OutPinId>,
    }

    impl Fixture {
        fn new() -> Self {
            let registry = bundled_registry();
            let mut snarl = Snarl::new();
            let log = snarl.insert_node(pos2(0.0, 0.0), GuiNode::new(registry.get("log").unwrap()));
            let texts = (0..3)
                .map(|_| OutPinId {
                    node: snarl
                        .insert_node(pos2(0.0, 0.0), GuiNode::new(registry.get("text").unwrap())),
                    output: 0,
                })
                .collect();
            Self {
                registry,
                snarl,
                log,
                texts,
            }
        }

        fn connect(&mut self, text: usize, input: usize) -> bool {
            let to = InPinId {
                node: self.log,
                input,
            };
            connect(&self.registry, &mut self.snarl, self.texts[text], to)
        }

        /// Texts wired into each pin of the log node.
        fn pins(&self) -> Vec<Vec<usize>> {
            (0..self.snarl[self.log].input_count())
                .map(|input| {
                    let remotes = self
                        .snarl
                        .in_pin(InPinId {
                            node: self.log,
                            input,
                        })
                        .remotes;
                    remotes
                        .iter()
                        .map(|remote| self.texts.iter().position(|text| text == remote).unwrap())
                        .collect()
                })
                .collect()
        }

        /// Texts feeding the log node when the graph runs, in order.
        fn run_order(&self) -> Vec<usize> {
            snapshot(&self.snarl)
                .sources(Pin::new(self.log, 0))
                .into_iter()
                .map(|source| {
                    self.texts
                        .iter()
                        .position(|&text| out_pin(text) == source)
                        .unwrap()
                })
                .collect()
        }
    }

    #[test]
    fn many_inputs_have_a_pin_per_wire_plus_an_empty_one() {
        let mut f = Fixture::new();
        assert_eq!(f.pins(), [Vec::<usize>::new()]);

        assert!(f.connect(0, 0));
        assert!(f.connect(1, 1));
        assert_eq!(f.pins(), [vec![0], vec![1], vec![]]);
        assert_eq!(f.run_order(), [0, 1]);

        // Dropped on a wired pin: inserted before it.
        assert!(f.connect(2, 0));
        assert_eq!(f.pins(), [vec![2], vec![0], vec![1], vec![]]);
        assert_eq!(f.run_order(), [2, 0, 1]);

        // Already wired: moved.
        assert!(f.connect(2, 3));
        assert_eq!(f.run_order(), [0, 1, 2]);
        assert!(f.connect(1, 0));
        assert_eq!(f.pins(), [vec![1], vec![0], vec![2], vec![]]);

        // The pin of a removed wire goes away.
        let log = f.log;
        f.snarl.drop_inputs(InPinId {
            node: log,
            input: 1,
        });
        layout_inputs(&f.registry, &mut f.snarl);
        assert_eq!(f.pins(), [vec![1], vec![2], vec![]]);
        assert_eq!(f.run_order(), [1, 2]);
    }

    #[test]
    fn wires_saved_on_a_single_many_pin_get_their_own_pins() {
        let mut f = Fixture::new();
        let log = f.log;
        f.snarl[log].input_pins.clear();
        for text in [2, 0] {
            f.snarl.connect(
                f.texts[text],
                InPinId {
                    node: log,
                    input: 0,
                },
            );
        }

        prune(&f.registry, &mut f.snarl);
        assert_eq!(f.pins(), [vec![0], vec![2], vec![]]);
    }
}
