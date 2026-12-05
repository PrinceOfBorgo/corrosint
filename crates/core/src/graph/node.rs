//! The [`Node`] trait and its type-erased counterpart [`NodeType`].

use {
    super::{
        data::Value,
        param::{ParamDefault, ParamMap, ParamSpec, ParamValue, Params},
        port::{Cardinality, InputSet, ItemType, OutputSet, PortSpec, PortType, PortValue},
        registry::Registry,
    },
    anyhow::{Context as _, Result, bail, ensure},
    serde::{Deserialize, Serialize},
    std::{future::Future, marker::PhantomData, ops::Deref, pin::Pin, sync::Mutex},
};

/// Static metadata of a node type.
#[derive(Clone, Copy, Debug)]
pub struct NodeInfo {
    /// Stable identifier, used for persistence. Never change it once released.
    pub kind: &'static str,
    pub title: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    /// One name per input port, in order.
    pub inputs: &'static [&'static str],
    /// One name per output port, in order.
    pub outputs: &'static [&'static str],
    pub params: &'static [ParamSpec],
}

impl NodeInfo {
    pub const fn new(kind: &'static str, title: &'static str) -> Self {
        Self {
            kind,
            title,
            category: "General",
            description: "",
            inputs: &[],
            outputs: &[],
            params: &[],
        }
    }

    pub const fn category(mut self, category: &'static str) -> Self {
        self.category = category;
        self
    }

    pub const fn description(mut self, description: &'static str) -> Self {
        self.description = description;
        self
    }

    pub const fn inputs(mut self, inputs: &'static [&'static str]) -> Self {
        self.inputs = inputs;
        self
    }

    pub const fn outputs(mut self, outputs: &'static [&'static str]) -> Self {
        self.outputs = outputs;
        self
    }

    pub const fn params(mut self, params: &'static [ParamSpec]) -> Self {
        self.params = params;
        self
    }
}

/// Execution context of a node: gives access to the parameters and lets the
/// node report messages (shown by the frontends).
pub struct Context {
    params: Params,
    reports: Mutex<Vec<String>>,
}

impl Context {
    pub fn new(params: Params) -> Self {
        Self {
            params,
            reports: Default::default(),
        }
    }

    pub fn report(&self, message: impl Into<String>) {
        self.reports.lock().unwrap().push(message.into());
    }

    pub fn into_reports(self) -> Vec<String> {
        self.reports.into_inner().unwrap()
    }
}

impl Deref for Context {
    type Target = Params;

    fn deref(&self) -> &Params {
        &self.params
    }
}

pub type InputsOf<N> = <<N as Node>::Inputs as InputSet>::Values;
pub type OutputsOf<N> = <<N as Node>::Outputs as OutputSet>::Values;

/// A node type. Its ports are derived from the `Inputs`/`Outputs` tuples, so
/// frontends can validate connections without any per-node configuration.
///
/// ```ignore
/// pub struct PagineBianche;
///
/// impl Node for PagineBianche {
///     const INFO: NodeInfo = NodeInfo::new("pagine_bianche", "Pagine Bianche")
///         .inputs(&["name", "location"])
///         .outputs(&["results"]);
///     type Inputs = (One<String>, One<String>);
///     type Outputs = (Many<PagineBiancheResult>,);
///
///     async fn run(&self, (name, location): InputsOf<Self>, _: &Context) -> Result<OutputsOf<Self>> {
///         ...
///     }
/// }
/// ```
pub trait Node: Sized + Send + Sync + 'static {
    const INFO: NodeInfo;

    /// Tuple of input ports, e.g. `(One<String>, Many<dyn Address>)`.
    type Inputs: InputSet;
    /// Tuple of output ports, e.g. `(Many<PagineBiancheResult>,)`; `()` for sinks.
    type Outputs: OutputSet;

    fn run(
        &self,
        inputs: InputsOf<Self>,
        ctx: &Context,
    ) -> impl Future<Output = Result<OutputsOf<Self>>> + Send;
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Type-erased implementation of a node. [`Node`]s get one automatically;
/// implement it directly for node types only known at runtime (e.g. scripts)
/// and wrap it with [`NodeType::from_runner`].
pub trait NodeRunner: Send + Sync + 'static {
    /// `inputs[i]` holds every value arriving at the declared input `i` (the
    /// parameters, wired or not, are in `ctx`). Must return one value per
    /// output port, matching the declared port types.
    fn run<'a>(
        &'a self,
        inputs: Vec<Vec<Value>>,
        ctx: &'a Context,
    ) -> BoxFuture<'a, Result<Vec<PortValue>>>;
}

struct TypedRunner<N>(N);

impl<N: Node> NodeRunner for TypedRunner<N> {
    fn run<'a>(
        &'a self,
        inputs: Vec<Vec<Value>>,
        ctx: &'a Context,
    ) -> BoxFuture<'a, Result<Vec<PortValue>>> {
        Box::pin(async move {
            let inputs = N::Inputs::extract(inputs, N::INFO.inputs)?;
            let outputs = self.0.run(inputs, ctx).await?;
            Ok(N::Outputs::wrap(outputs))
        })
    }
}

struct SignatureCheck<N>(PhantomData<N>);

impl<N: Node> SignatureCheck<N> {
    const OK: () = {
        assert!(
            N::INFO.inputs.len() == <N::Inputs as InputSet>::LEN,
            "NodeInfo::inputs must name every input port"
        );
        assert!(
            N::INFO.outputs.len() == <N::Outputs as OutputSet>::LEN,
            "NodeInfo::outputs must name every output port"
        );
    };
}

/// Type-erased node type, as stored in the [`Registry`](super::Registry).
pub struct NodeType {
    info: NodeInfo,
    /// The declared inputs, followed by one input per parameter.
    inputs: Vec<PortSpec>,
    outputs: Vec<PortSpec>,
    runner: Box<dyn NodeRunner>,
}

fn port_specs(names: &'static [&'static str], types: Vec<PortType>) -> Vec<PortSpec> {
    names
        .iter()
        .zip(types)
        .map(|(&name, ty)| PortSpec { name, ty })
        .collect()
}

/// The declared inputs followed by the inputs of the parameters, which must
/// not share their names.
fn input_specs(info: &NodeInfo, types: Vec<PortType>) -> Result<Vec<PortSpec>> {
    for param in info.params {
        ensure!(
            !info.inputs.contains(&param.name),
            "parameter `{}` has the same name as an input",
            param.name
        );
    }
    let params = info.params.iter().map(|param| PortSpec {
        name: param.name,
        ty: param.default.port_type(),
    });
    Ok(port_specs(info.inputs, types)
        .into_iter()
        .chain(params)
        .collect())
}

impl NodeType {
    /// # Panics
    ///
    /// If a parameter has the same name as an input.
    pub fn new<N: Node>(node: N) -> Self {
        // Fails to compile if port names and port types disagree.
        #[allow(clippy::let_unit_value)]
        let () = SignatureCheck::<N>::OK;

        let inputs = input_specs(&N::INFO, N::Inputs::port_types())
            .unwrap_or_else(|error| panic!("node `{}`: {error}", N::INFO.kind));
        Self {
            info: N::INFO,
            inputs,
            outputs: port_specs(N::INFO.outputs, N::Outputs::port_types()),
            runner: Box::new(TypedRunner(node)),
        }
    }

    /// A node type whose ports are only known at runtime. `inputs` and
    /// `outputs` are the types of the ports named in `info`.
    pub fn from_runner(
        info: NodeInfo,
        inputs: Vec<PortType>,
        outputs: Vec<PortType>,
        runner: impl NodeRunner,
    ) -> Result<Self> {
        ensure!(
            info.inputs.len() == inputs.len() && info.outputs.len() == outputs.len(),
            "every port must have a name and a type"
        );
        for (name, output) in info.outputs.iter().zip(&outputs) {
            ensure!(
                output.cardinality != Cardinality::Optional,
                "output `{name}` cannot be optional"
            );
            ensure!(
                !matches!(output.item, ItemType::Capability(_)),
                "output `{name}` must have a concrete or generic type, not `{output}`"
            );
        }
        Ok(Self {
            info,
            inputs: input_specs(&info, inputs)?,
            outputs: port_specs(info.outputs, outputs),
            runner: Box::new(runner),
        })
    }

    pub fn info(&self) -> &NodeInfo {
        &self.info
    }

    pub fn kind(&self) -> &'static str {
        self.info.kind
    }

    /// The declared inputs, followed by one optional input per parameter
    /// (see [`NodeType::param_input`]).
    pub fn inputs(&self) -> &[PortSpec] {
        &self.inputs
    }

    pub fn outputs(&self) -> &[PortSpec] {
        &self.outputs
    }

    pub fn params(&self) -> &'static [ParamSpec] {
        self.info.params
    }

    /// Input of the parameter at `index` in [`NodeType::params`].
    pub fn param_input(&self, index: usize) -> usize {
        self.info.inputs.len() + index
    }

    /// The parameter set by input `port`, if it is the input of a parameter.
    pub fn input_param(&self, port: usize) -> Option<&'static ParamSpec> {
        self.info
            .params
            .get(port.checked_sub(self.info.inputs.len())?)
    }

    /// A sink has no outputs: it only performs side effects (log, browser, ...).
    pub fn is_sink(&self) -> bool {
        self.outputs.is_empty()
    }

    /// Runs the node with the parameter values `params`, returning its
    /// outputs and reports. `inputs[i]` holds every value arriving at input
    /// `i`; a value arriving at the input of a parameter replaces its value.
    pub async fn run(
        &self,
        inputs: Vec<Vec<Value>>,
        params: ParamMap,
    ) -> Result<(Vec<PortValue>, Vec<String>)> {
        let (inputs, params) = self.bind_params(inputs, params)?;
        let ctx = Context::new(params);
        let outputs = self.runner.run(inputs, &ctx).await?;
        ensure!(
            outputs.len() == self.outputs.len(),
            "produced {} outputs instead of {}",
            outputs.len(),
            self.outputs.len()
        );
        Ok((outputs, ctx.into_reports()))
    }

    /// Splits `inputs` into the values of the declared inputs and the
    /// parameters, with the values of the parameter inputs in place of `params`.
    fn bind_params(
        &self,
        mut inputs: Vec<Vec<Value>>,
        mut params: ParamMap,
    ) -> Result<(Vec<Vec<Value>>, Params)> {
        inputs.resize_with(self.inputs.len(), Vec::new);
        let wired = inputs.split_off(self.info.inputs.len());
        for (spec, values) in self.info.params.iter().zip(wired) {
            let value = match <[Value; 1]>::try_from(values) {
                Ok([value]) => value,
                Err(values) if values.is_empty() => continue,
                Err(values) => bail!(
                    "parameter `{}`: expected at most one value, got {}",
                    spec.name,
                    values.len()
                ),
            };
            let param = ParamValue::from_value(&value, spec.default).with_context(|| {
                format!(
                    "parameter `{}`: expected `{}`, got `{}`",
                    spec.name,
                    spec.default.type_info().name(),
                    value.type_info().name()
                )
            })?;
            ensure!(
                spec.allows(&param),
                "parameter `{}`: {param:?} is not one of {:?}",
                spec.name,
                spec.choices
            );
            params.insert(spec.name.to_owned(), param);
        }
        Ok((inputs, Params::new(self.info.params, params)))
    }
}

/// A node placed in a graph: its type, configured inputs, parameters and label.
/// This is what frontends store and persist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeInstance {
    pub kind: String,
    /// Direct values for supported, unconnected input ports.
    #[serde(default)]
    pub input_values: ParamMap,
    #[serde(default)]
    pub params: ParamMap,
    /// Name given by the user, shown instead of the title of the node type.
    /// Never empty: see [`NodeInstance::set_label`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl NodeInstance {
    pub fn new(node_type: &NodeType) -> Self {
        Self {
            kind: node_type.kind().to_owned(),
            input_values: node_type
                .inputs()
                .iter()
                .enumerate()
                .filter_map(|(index, input)| {
                    if node_type.input_param(index).is_some()
                        || input.ty.cardinality == Cardinality::Optional
                    {
                        return None;
                    }
                    Some((
                        input.name.to_owned(),
                        ParamDefault::for_port(input.ty, None)?.to_value(),
                    ))
                })
                .collect(),
            params: node_type
                .params()
                .iter()
                .map(|spec| (spec.name.to_owned(), spec.default.to_value()))
                .collect(),
            label: None,
        }
    }

    /// Sets the label, trimmed; a blank one removes it.
    pub fn set_label(&mut self, label: &str) {
        let label = label.trim();
        self.label = (!label.is_empty()).then(|| label.to_owned());
    }

    /// The label, or else the title of the node type, or else its kind.
    pub fn name<'a>(&'a self, registry: &'a Registry) -> &'a str {
        match (&self.label, registry.get(&self.kind)) {
            (Some(label), _) => label,
            (None, Some(node_type)) => node_type.info().title,
            (None, None) => &self.kind,
        }
    }
}
