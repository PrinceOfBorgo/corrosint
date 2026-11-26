//! Connection rules, derived purely from node signatures.
//!
//! * an output can feed an input if its item type matches the input's
//!   requirement (same concrete type, or a type providing the capability);
//! * `Many` outputs can only feed `Many` inputs; `One` outputs feed anything;
//! * `Generic` ports of a node share a type variable bound by the first
//!   connected generic input; generic outputs take that type;
//! * the graph must stay acyclic.

use {
    super::{
        data::TypeInfo,
        node::{NodeInstance, NodeType},
        port::{Cardinality, ItemType, PortType},
        registry::Registry,
    },
    std::{collections::HashSet, fmt::Debug, hash::Hash, sync::Arc},
};

const MAX_DEPTH: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pin<Id> {
    pub node: Id,
    pub port: usize,
}

impl<Id> Pin<Id> {
    pub fn new(node: Id, port: usize) -> Self {
        Self { node, port }
    }
}

/// A connection from an output pin to an input pin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Wire<Id> {
    pub from: Pin<Id>,
    pub to: Pin<Id>,
}

/// Read access to a graph, implemented by every frontend's graph storage.
pub trait GraphView {
    type Id: Copy + Eq + Hash + Debug;

    fn node(&self, id: Self::Id) -> Option<&NodeInstance>;

    fn wires(&self) -> Vec<Wire<Self::Id>>;

    /// Output pins wired into the input pin `to`, in the order their values
    /// are concatenated.
    fn sources(&self, to: Pin<Self::Id>) -> Vec<Pin<Self::Id>> {
        self.wires()
            .into_iter()
            .filter(|wire| wire.to == to)
            .map(|wire| wire.from)
            .collect()
    }
}

/// Result of a compatibility check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compat {
    Yes,
    /// The output is an unbound generic: allowed, re-checked once bound.
    Unknown,
    No,
}

impl Compat {
    pub fn allowed(self) -> bool {
        self != Compat::No
    }
}

/// Type produced by an output pin, after generic resolution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputType {
    /// `None` for generic outputs whose type variable is not bound yet.
    pub ty: Option<&'static TypeInfo>,
    pub cardinality: Cardinality,
}

impl OutputType {
    /// Type of an output port of a node that is not connected to anything.
    pub fn unbound(port: PortType) -> Self {
        Self {
            ty: match port.item {
                ItemType::Concrete(ty) => Some(ty),
                ItemType::Capability(_) | ItemType::Generic => None,
            },
            cardinality: port.cardinality,
        }
    }
}

/// Can `output` feed `input`? `binding` is the type already bound to the
/// input node's type variable (only relevant for generic inputs).
pub fn accepts(input: PortType, output: OutputType, binding: Option<&'static TypeInfo>) -> Compat {
    if output.cardinality == Cardinality::Many && input.cardinality != Cardinality::Many {
        return Compat::No;
    }

    let Some(ty) = output.ty else {
        return Compat::Unknown;
    };

    let ok = match input.item {
        ItemType::Concrete(expected) => ty == expected,
        ItemType::Capability(capability) => ty.has_capability(&capability),
        ItemType::Generic => binding.is_none_or(|bound| bound == ty),
    };

    if ok { Compat::Yes } else { Compat::No }
}

/// Index of the best input of `node_type` that can receive `output`
/// (certain matches are preferred over unknown ones).
pub fn compatible_input(node_type: &NodeType, output: OutputType) -> Option<usize> {
    best_port(
        node_type
            .inputs()
            .iter()
            .map(|input| accepts(input.ty, output, None)),
    )
}

/// Index of the best output of `node_type` that can feed `input`.
pub fn compatible_output(
    node_type: &NodeType,
    input: PortType,
    binding: Option<&'static TypeInfo>,
) -> Option<usize> {
    best_port(
        node_type
            .outputs()
            .iter()
            .map(|output| accepts(input, OutputType::unbound(output.ty), binding)),
    )
}

fn best_port(compat: impl Iterator<Item = Compat> + Clone) -> Option<usize> {
    compat
        .clone()
        .position(|c| c == Compat::Yes)
        .or_else(|| compat.clone().position(|c| c == Compat::Unknown))
}

/// Type checks a graph against the signatures in a [`Registry`].
pub struct TypeChecker<'a, G> {
    registry: &'a Registry,
    graph: &'a G,
}

impl<'a, G: GraphView> TypeChecker<'a, G> {
    pub fn new(registry: &'a Registry, graph: &'a G) -> Self {
        Self { registry, graph }
    }

    pub fn node_type(&self, node: G::Id) -> Option<&'a Arc<NodeType>> {
        self.registry.get(&self.graph.node(node)?.kind)
    }

    pub fn input_port(&self, pin: Pin<G::Id>) -> Option<PortType> {
        Some(self.node_type(pin.node)?.inputs().get(pin.port)?.ty)
    }

    /// Resolved type of an output pin, `None` if the pin does not exist.
    pub fn output_type(&self, pin: Pin<G::Id>) -> Option<OutputType> {
        self.output_type_at(pin, 0)
    }

    /// Type bound to the type variable of `node`.
    pub fn generic_binding(&self, node: G::Id) -> Option<&'static TypeInfo> {
        self.binding_at(node, &|_| false, 0)
    }

    /// Type actually flowing into an input pin (first connected source).
    pub fn incoming_type(&self, pin: Pin<G::Id>) -> Option<&'static TypeInfo> {
        self.graph
            .sources(pin)
            .into_iter()
            .find_map(|source| self.output_type(source)?.ty)
    }

    pub fn check_wire(&self, wire: Wire<G::Id>) -> Compat {
        self.check(wire, &|other| *other == wire)
    }

    /// Whether a new wire `from -> to` is allowed. For single-value inputs the
    /// wires already connected to `to` are assumed to be replaced.
    pub fn can_connect(&self, from: Pin<G::Id>, to: Pin<G::Id>) -> bool {
        if from.node == to.node || self.reachable(to.node, from.node) {
            return false;
        }
        let Some(input) = self.input_port(to) else {
            return false;
        };
        let replaces = input.cardinality != Cardinality::Many;
        self.check(Wire { from, to }, &|other| replaces && other.to == to)
            .allowed()
    }

    /// Wires that violate the rules (e.g. after a generic node got re-bound).
    /// Removing them may invalidate others: call until it returns nothing.
    pub fn invalid_wires(&self) -> Vec<Wire<G::Id>> {
        let mut seen_single_inputs = HashSet::new();
        self.graph
            .wires()
            .into_iter()
            .filter(|&wire| {
                if wire.from.node == wire.to.node || !self.check_wire(wire).allowed() {
                    return true;
                }
                let single = self
                    .input_port(wire.to)
                    .is_some_and(|port| port.cardinality != Cardinality::Many);
                single && !seen_single_inputs.insert(wire.to)
            })
            .collect()
    }

    fn check(&self, wire: Wire<G::Id>, exclude: &dyn Fn(&Wire<G::Id>) -> bool) -> Compat {
        let (Some(input), Some(output)) = (self.input_port(wire.to), self.output_type(wire.from))
        else {
            return Compat::No;
        };
        let binding = match input.item {
            ItemType::Generic => self.binding_at(wire.to.node, exclude, 0),
            _ => None,
        };
        accepts(input, output, binding)
    }

    fn output_type_at(&self, pin: Pin<G::Id>, depth: usize) -> Option<OutputType> {
        let port = self.node_type(pin.node)?.outputs().get(pin.port)?.ty;
        let ty = match port.item {
            ItemType::Concrete(ty) => Some(ty),
            ItemType::Generic if depth < MAX_DEPTH => {
                self.binding_at(pin.node, &|_| false, depth + 1)
            }
            _ => None,
        };
        Some(OutputType {
            ty,
            cardinality: port.cardinality,
        })
    }

    fn binding_at(
        &self,
        node: G::Id,
        exclude: &dyn Fn(&Wire<G::Id>) -> bool,
        depth: usize,
    ) -> Option<&'static TypeInfo> {
        let node_type = self.node_type(node)?;
        node_type
            .inputs()
            .iter()
            .enumerate()
            .filter(|(_, input)| input.ty.item == ItemType::Generic)
            .flat_map(|(port, _)| {
                let to = Pin::new(node, port);
                self.graph
                    .sources(to)
                    .into_iter()
                    .filter(move |&from| !exclude(&Wire { from, to }))
            })
            .find_map(|source| self.output_type_at(source, depth + 1)?.ty)
    }

    /// Whether `target` is reachable from `start` following wires downstream.
    fn reachable(&self, start: G::Id, target: G::Id) -> bool {
        let wires = self.graph.wires();
        let mut visited = HashSet::new();
        let mut stack = vec![start];
        while let Some(node) = stack.pop() {
            if node == target {
                return true;
            }
            if visited.insert(node) {
                stack.extend(
                    wires
                        .iter()
                        .filter(|wire| wire.from.node == node)
                        .map(|wire| wire.to.node),
                );
            }
        }
        false
    }
}
