//! Execution of script nodes.

use {
    super::{
        declaration::{Builtin, Port, PortItem},
        host::{self, RunState},
        item::Item,
    },
    crate::graph::{BoxFuture, Cardinality, Context, NodeRunner, Params, PortValue, Value},
    anyhow::{Context as _, Result, anyhow, bail, ensure},
    rhai::{AST, Array, CallFnOptions, Dynamic, Engine, Map, Scope},
    std::sync::Arc,
};

/// A node implemented by the `run` function of a script.
pub(super) struct ScriptNode(Arc<Inner>);

struct Inner {
    engine: Arc<Engine>,
    ast: Arc<AST>,
    /// Script path, for error messages.
    source: String,
    inputs: Vec<Port>,
    outputs: Vec<Port>,
}

impl ScriptNode {
    pub(super) fn new(
        engine: Arc<Engine>,
        ast: Arc<AST>,
        source: String,
        inputs: Vec<Port>,
        outputs: Vec<Port>,
    ) -> Self {
        Self(Arc::new(Inner {
            engine,
            ast,
            source,
            inputs,
            outputs,
        }))
    }
}

impl NodeRunner for ScriptNode {
    fn run<'a>(
        &'a self,
        inputs: Vec<Vec<Value>>,
        ctx: &'a Context,
    ) -> BoxFuture<'a, Result<Vec<PortValue>>> {
        let inner = Arc::clone(&self.0);
        let state = RunState::new(Params::clone(ctx));
        Box::pin(async move {
            // Scripts are synchronous and may wait for the network.
            let task_state = Arc::clone(&state);
            let outputs = tokio::task::spawn_blocking(move || inner.run(inputs, task_state)).await;
            for report in state.take_reports() {
                ctx.report(report);
            }
            outputs.map_err(|error| anyhow!("the script crashed: {error}"))?
        })
    }
}

impl Inner {
    fn run(&self, inputs: Vec<Vec<Value>>, state: Arc<RunState>) -> Result<Vec<PortValue>> {
        let result = self.call(inputs, state);
        host::clear_html_cache();
        result.with_context(|| self.source.clone())
    }

    fn call(&self, inputs: Vec<Vec<Value>>, state: Arc<RunState>) -> Result<Vec<PortValue>> {
        let args = self
            .inputs
            .iter()
            .zip(inputs)
            .map(|(port, values)| {
                to_script(port, values).with_context(|| format!("input `{}`", port.name))
            })
            .collect::<Result<Vec<_>>>()?;

        let returned = self
            .engine
            .call_fn_with_options::<Dynamic>(
                CallFnOptions::new().with_tag(state),
                &mut Scope::new(),
                &self.ast,
                "run",
                args,
            )
            .map_err(|error| anyhow!("{error}"))?;

        let output = |port: &Port, value| {
            from_script(&self.engine, port, value)
                .with_context(|| format!("output `{}`", port.name))
        };
        match self.outputs.as_slice() {
            [] => Ok(Vec::new()),
            [port] => Ok(vec![output(port, returned)?]),
            ports => {
                let ty = returned.type_name();
                let mut values = returned.try_cast::<Map>().with_context(|| {
                    format!("`run` must return a map with one entry per output, not `{ty}`")
                })?;
                ports
                    .iter()
                    .map(|port| {
                        let value = values
                            .remove(port.name)
                            .with_context(|| format!("`run` returned no `{}`", port.name))?;
                        output(port, value)
                    })
                    .collect()
            }
        }
    }
}

/// Built-in types are passed as Rhai values, everything else as [`Item`]s.
fn to_script(port: &Port, values: Vec<Value>) -> Result<Dynamic> {
    let convert = |value: Value| -> Result<Dynamic> {
        let ty = value.type_info();
        match &port.item {
            PortItem::Builtin(builtin) => {
                return builtin_to_script(*builtin, &value).with_context(|| {
                    format!("expected `{}`, got `{}`", builtin.info().name(), ty.name())
                });
            }
            PortItem::Record(record) => ensure!(
                ty == record.info(),
                "expected `{}`, got `{}`",
                record.name(),
                ty.name()
            ),
            PortItem::Capability(capability) => ensure!(
                ty.has_capability(capability),
                "`{}` does not provide `{}`",
                ty.name(),
                capability.name
            ),
            PortItem::Generic => {}
        }
        Ok(Dynamic::from(Item(value)))
    };

    match port.cardinality {
        Cardinality::One => match <[Value; 1]>::try_from(values) {
            Ok([value]) => convert(value),
            Err(values) if values.is_empty() => bail!("not connected"),
            Err(values) => bail!("expected one value, got {}", values.len()),
        },
        Cardinality::Optional => match <[Value; 1]>::try_from(values) {
            Ok([value]) => convert(value),
            Err(values) if values.is_empty() => Ok(Dynamic::UNIT),
            Err(values) => bail!("expected at most one value, got {}", values.len()),
        },
        Cardinality::Many => values
            .into_iter()
            .map(convert)
            .collect::<Result<Array>>()
            .map(Dynamic::from),
    }
}

fn from_script(engine: &Engine, port: &Port, value: Dynamic) -> Result<PortValue> {
    match port.cardinality {
        Cardinality::Many => {
            let ty = value.type_name();
            let values = value
                .try_cast::<Array>()
                .with_context(|| format!("expected an array, got `{ty}`"))?;
            values
                .into_iter()
                .enumerate()
                .map(|(i, value)| {
                    item_from_script(engine, &port.item, value).with_context(|| format!("item {i}"))
                })
                .collect::<Result<_>>()
                .map(PortValue::Many)
        }
        _ => item_from_script(engine, &port.item, value).map(PortValue::One),
    }
}

/// Rhai values become built-in values, maps become records of the port's
/// type, and items are passed on unchanged.
fn item_from_script(engine: &Engine, item: &PortItem, value: Dynamic) -> Result<Value> {
    let ty = value.type_name();
    if let Some(Item(value)) = value.clone().try_cast::<Item>() {
        let expected = match item {
            PortItem::Builtin(builtin) => Some(builtin.info()),
            PortItem::Record(record) => Some(record.info()),
            PortItem::Capability(_) | PortItem::Generic => None,
        };
        if let Some(expected) = expected {
            ensure!(
                value.type_info() == expected,
                "expected `{}`, got `{}`",
                expected.name(),
                value.type_info().name()
            );
        }
        return Ok(value);
    }

    match item {
        PortItem::Builtin(builtin) => builtin_from_script(*builtin, value),
        PortItem::Record(record) => {
            let fields = value.try_cast::<Map>().with_context(|| {
                format!(
                    "expected a map with the fields of `{}`, got `{ty}`",
                    record.name()
                )
            })?;
            record.make(engine, fields)
        }
        PortItem::Generic => bail!("expected one of the input items, got `{ty}`"),
        PortItem::Capability(_) => unreachable!("outputs cannot require a capability"),
    }
}

fn builtin_to_script(builtin: Builtin, value: &Value) -> Option<Dynamic> {
    Some(match builtin {
        Builtin::Text => String::clone(&*value.downcast::<String>()?).into(),
        Builtin::Integer => (*value.downcast::<i64>()?).into(),
        Builtin::Float => (*value.downcast::<f64>()?).into(),
        Builtin::Bool => (*value.downcast::<bool>()?).into(),
    })
}

/// Integers are accepted as floats too.
fn builtin_from_script(builtin: Builtin, value: Dynamic) -> Result<Value> {
    let ty = value.type_name();
    let (value, expected) = match builtin {
        Builtin::Text => (value.into_string().ok().map(Value::new), "a string"),
        Builtin::Integer => (value.as_int().ok().map(Value::new), "an integer"),
        Builtin::Float => {
            let float = value
                .as_float()
                .or_else(|_| value.as_int().map(|int| int as f64));
            (float.ok().map(Value::new), "a number")
        }
        Builtin::Bool => (value.as_bool().ok().map(Value::new), "a bool"),
    };
    value.with_context(|| format!("expected {expected}, got `{ty}`"))
}
