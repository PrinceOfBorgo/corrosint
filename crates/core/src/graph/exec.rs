//! Execution of a graph snapshot.

use {
    super::{
        data::Value,
        node::NodeInstance,
        param::ParamDefault,
        port::{Cardinality, PortValue},
        registry::Registry,
        typing::{GraphView, Pin, TypeChecker, Wire},
    },
    std::{
        collections::{HashMap, HashSet},
        fmt::Debug,
        hash::Hash,
    },
};

const PREVIEW_ITEMS: usize = 20;

/// An owned graph, e.g. a snapshot of the GUI graph sent to a worker task.
/// `Many` inputs receive the values of their wires in the order of `wires`.
#[derive(Clone, Debug)]
pub struct Graph<Id> {
    pub nodes: HashMap<Id, NodeInstance>,
    pub wires: Vec<Wire<Id>>,
}

impl<Id> Default for Graph<Id> {
    fn default() -> Self {
        Self {
            nodes: HashMap::new(),
            wires: Vec::new(),
        }
    }
}

impl<Id: Copy + Eq + Hash + Debug> GraphView for Graph<Id> {
    type Id = Id;

    fn node(&self, id: Id) -> Option<&NodeInstance> {
        self.nodes.get(&id)
    }

    fn wires(&self) -> Vec<Wire<Id>> {
        self.wires.clone()
    }
}

/// Summary of the values produced by an output port.
#[derive(Clone, Debug)]
pub struct OutputPreview {
    pub name: &'static str,
    pub count: usize,
    /// Text of the first items.
    pub items: Vec<String>,
}

impl OutputPreview {
    fn new(name: &'static str, value: &PortValue) -> Self {
        let values = value.values();
        Self {
            name,
            count: values.len(),
            items: values
                .iter()
                .take(PREVIEW_ITEMS)
                .map(|value| {
                    value
                        .display()
                        .unwrap_or_else(|| format!("<{}>", value.type_info().name()))
                })
                .collect(),
        }
    }
}

/// Progress notifications emitted while executing.
#[derive(Clone, Debug)]
pub enum NodeEvent {
    Started,
    Finished {
        outputs: Vec<OutputPreview>,
        reports: Vec<String>,
    },
    Failed(String),
}

pub type NodeResult = Result<Vec<PortValue>, String>;

/// Runs `targets` and every node they depend on (each node at most once),
/// calling `on_event` as nodes start and finish.
pub async fn execute<Id>(
    registry: &Registry,
    graph: &Graph<Id>,
    targets: &[Id],
    mut on_event: impl FnMut(Id, NodeEvent) + Send,
) -> HashMap<Id, NodeResult>
where
    Id: Copy + Eq + Hash + Ord + Debug + Send + Sync,
{
    let checker = TypeChecker::new(registry, graph);
    let invalid: HashSet<_> = checker.invalid_wires().into_iter().collect();
    let mut results: HashMap<Id, NodeResult> = HashMap::new();

    for id in execution_order(graph, targets) {
        let result = match prepare_inputs(registry, graph, &invalid, &results, id) {
            Err(error) => Err(error),
            Ok((node_type, inputs)) => {
                on_event(id, NodeEvent::Started);
                let params = graph.nodes[&id].params.clone();
                match node_type.run(inputs, params).await {
                    Ok((outputs, reports)) => {
                        let previews = node_type
                            .outputs()
                            .iter()
                            .zip(&outputs)
                            .map(|(spec, value)| OutputPreview::new(spec.name, value))
                            .collect();
                        on_event(
                            id,
                            NodeEvent::Finished {
                                outputs: previews,
                                reports,
                            },
                        );
                        Ok(outputs)
                    }
                    Err(error) => Err(format!("{error:#}")),
                }
            }
        };

        if let Err(error) = &result {
            on_event(id, NodeEvent::Failed(error.clone()));
        }
        results.insert(id, result);
    }

    results
}

type PreparedNode<'a> = (&'a std::sync::Arc<super::NodeType>, Vec<Vec<Value>>);

fn prepare_inputs<'a, Id>(
    registry: &'a Registry,
    graph: &Graph<Id>,
    invalid: &HashSet<Wire<Id>>,
    results: &HashMap<Id, NodeResult>,
    id: Id,
) -> Result<PreparedNode<'a>, String>
where
    Id: Copy + Eq + Hash + Ord + Debug,
{
    let instance = graph.nodes.get(&id).ok_or("node not found")?;
    let node_type = registry
        .get(&instance.kind)
        .ok_or_else(|| format!("unknown node kind `{}`", instance.kind))?;
    let checker = TypeChecker::new(registry, graph);
    let binding = checker.generic_binding(id);

    let mut inputs = Vec::with_capacity(node_type.inputs().len());
    for (port, spec) in node_type.inputs().iter().enumerate() {
        let to = Pin::new(id, port);
        let sources = graph.sources(to);
        let linked = !sources.is_empty();
        let mut values = Vec::new();
        for from in sources {
            if invalid.contains(&Wire { from, to }) {
                return Err(format!("invalid connection to input `{}`", spec.name));
            }
            let upstream = match results.get(&from.node) {
                Some(Ok(outputs)) => outputs.get(from.port).map(PortValue::values),
                Some(Err(_)) => {
                    let name = graph
                        .nodes
                        .get(&from.node)
                        .map_or("?", |n| n.name(registry));
                    return Err(format!("upstream `{name}` of `{}` failed", spec.name));
                }
                None => None,
            };
            let upstream =
                upstream.ok_or_else(|| format!("missing upstream value for `{}`", spec.name))?;
            values.extend_from_slice(upstream);
        }
        if !linked && node_type.input_param(port).is_none() {
            let default = match spec.ty.cardinality {
                Cardinality::Optional => None,
                _ => ParamDefault::for_port(spec.ty, binding).map(ParamDefault::to_value),
            };
            let value = instance.input_values.get(spec.name).cloned().or(default);
            if let Some(value) = value {
                values.push(value.into_value());
            }
        }
        inputs.push(values);
    }

    Ok((node_type, inputs))
}

/// Dependencies first. Nodes involved in a cycle are skipped by the DFS and
/// then fail for missing upstream values.
fn execution_order<Id>(graph: &Graph<Id>, targets: &[Id]) -> Vec<Id>
where
    Id: Copy + Eq + Hash + Ord + Debug,
{
    fn visit<Id: Copy + Eq + Hash + Ord + Debug>(
        graph: &Graph<Id>,
        id: Id,
        visiting: &mut HashSet<Id>,
        done: &mut HashSet<Id>,
        order: &mut Vec<Id>,
    ) {
        if done.contains(&id) || !visiting.insert(id) {
            return;
        }
        let mut upstream: Vec<Id> = graph
            .wires
            .iter()
            .filter(|wire| wire.to.node == id)
            .map(|wire| wire.from.node)
            .collect();
        upstream.sort();
        upstream.dedup();
        for source in upstream {
            visit(graph, source, visiting, done, order);
        }
        visiting.remove(&id);
        done.insert(id);
        order.push(id);
    }

    let mut order = Vec::new();
    let (mut visiting, mut done) = (HashSet::new(), HashSet::new());
    for &target in targets {
        visit(graph, target, &mut visiting, &mut done, &mut order);
    }
    order
}
