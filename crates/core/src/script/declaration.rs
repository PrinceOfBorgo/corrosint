//! Parsing of the declarations returned by `node()` and `types()`.

use {
    super::{
        intern::{SliceTable, intern},
        record::RecordType,
    },
    crate::{
        Address, Phone, TryToLatLng,
        graph::{
            CapabilityInfo, Cardinality, ItemType, NodeInfo, ParamDefault, ParamSpec, PortType,
            TypeInfo,
        },
    },
    anyhow::{Context as _, Result, bail, ensure},
    rhai::{Array, Dynamic, Map},
    std::{collections::HashMap, fmt::Display, sync::Arc},
};

/// Record types declared by scripts, by name.
pub(super) type Types = HashMap<String, Arc<RecordType>>;

/// Types handed to scripts as Rhai values instead of items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Builtin {
    Text,
    Integer,
    Float,
    Bool,
}

impl Builtin {
    const ALL: [Builtin; 4] = [
        Builtin::Text,
        Builtin::Integer,
        Builtin::Float,
        Builtin::Bool,
    ];

    pub(super) fn info(self) -> &'static TypeInfo {
        match self {
            Builtin::Text => TypeInfo::of::<String>(),
            Builtin::Integer => TypeInfo::of::<i64>(),
            Builtin::Float => TypeInfo::of::<f64>(),
            Builtin::Bool => TypeInfo::of::<bool>(),
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|builtin| builtin.info().name() == name)
    }
}

pub(super) fn is_builtin_type(name: &str) -> bool {
    Builtin::named(name).is_some()
}

fn capability(name: &str) -> Result<CapabilityInfo> {
    Ok(match name {
        "Display" => CapabilityInfo::of::<dyn Display>(),
        "Address" => CapabilityInfo::of::<dyn Address>(),
        "Position" => CapabilityInfo::of::<dyn TryToLatLng>(),
        "Phone" => CapabilityInfo::of::<dyn Phone>(),
        _ => bail!("unknown capability `{name}` (expected Display, Address, Position or Phone)"),
    })
}

/// What a script port carries.
#[derive(Clone)]
pub(super) enum PortItem {
    Builtin(Builtin),
    Record(Arc<RecordType>),
    Capability(CapabilityInfo),
    Generic,
}

impl PortItem {
    pub(super) fn item_type(&self) -> ItemType {
        match self {
            PortItem::Builtin(builtin) => ItemType::Concrete(builtin.info()),
            PortItem::Record(record) => ItemType::Concrete(record.info()),
            PortItem::Capability(capability) => ItemType::Capability(*capability),
            PortItem::Generic => ItemType::Generic,
        }
    }
}

#[derive(Clone)]
pub(super) struct Port {
    pub(super) name: &'static str,
    pub(super) item: PortItem,
    pub(super) cardinality: Cardinality,
}

impl Port {
    pub(super) fn port_type(&self) -> PortType {
        PortType {
            item: self.item.item_type(),
            cardinality: self.cardinality,
        }
    }

    /// Parses `name: Type`, where `Type` is `X`, `[X]` (many) or `Option<X>`,
    /// and `X` is a built-in or record type name, `impl Capability` or `T` (generic).
    fn parse(declaration: &str, types: &Types) -> Result<Self> {
        let (name, ty) = declaration
            .split_once(':')
            .with_context(|| format!("port `{declaration}` must look like `name: Type`"))?;
        let name = name.trim();
        ensure!(!name.is_empty(), "port `{declaration}` has no name");

        let ty = ty.trim();
        let (cardinality, item) = if let Some(item) = strip(ty, "[", "]") {
            (Cardinality::Many, item)
        } else if let Some(item) = strip(ty, "Option<", ">") {
            (Cardinality::Optional, item)
        } else {
            (Cardinality::One, ty)
        };

        let item = item.trim();
        let item = if item == "T" {
            PortItem::Generic
        } else if let Some(builtin) = Builtin::named(item) {
            PortItem::Builtin(builtin)
        } else {
            match item.strip_prefix("impl ") {
                Some(capability_name) => PortItem::Capability(capability(capability_name.trim())?),
                None => PortItem::Record(
                    types
                        .get(item)
                        .with_context(|| format!("unknown type `{item}` in port `{name}`"))?
                        .clone(),
                ),
            }
        };

        Ok(Self {
            name: intern(name),
            item,
            cardinality,
        })
    }
}

fn strip<'a>(text: &'a str, prefix: &str, suffix: &str) -> Option<&'a str> {
    text.strip_prefix(prefix)?.strip_suffix(suffix)
}

/// Signature of a script node, as declared by its `node()` function.
pub(super) struct NodeDeclaration {
    pub(super) info: NodeInfo,
    pub(super) inputs: Vec<Port>,
    pub(super) outputs: Vec<Port>,
}

impl NodeDeclaration {
    pub(super) fn parse(declaration: Dynamic, types: &Types) -> Result<Self> {
        static NAMES: SliceTable<&'static str> = SliceTable::new();
        static PARAMS: SliceTable<ParamSpec> = SliceTable::new();

        let mut fields = Fields::new(declaration, "`node()`")?;
        let kind = fields
            .string("kind")?
            .context("`node()` must declare a `kind`")?;
        ensure!(
            !kind.is_empty() && kind.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
            "`kind` must only contain letters, digits and `_`"
        );
        let title = fields.string("title")?.unwrap_or_else(|| kind.clone());
        let category = fields
            .string("category")?
            .unwrap_or_else(|| "General".into());
        let description = fields.string("description")?.unwrap_or_default();

        let ports = |fields: &mut Fields, key| -> Result<Vec<Port>> {
            fields
                .array(key)?
                .into_iter()
                .map(|port| {
                    let port = port
                        .into_string()
                        .map_err(|ty| anyhow::anyhow!("`{key}` must be strings, not `{ty}`"))?;
                    Port::parse(&port, types)
                })
                .collect()
        };
        let inputs = ports(&mut fields, "inputs")?;
        let outputs = ports(&mut fields, "outputs")?;
        let params = fields
            .array("params")?
            .into_iter()
            .map(parse_param)
            .collect::<Result<Vec<_>>>()?;
        fields.finish()?;

        for (i, port) in inputs.iter().enumerate() {
            ensure!(
                !inputs[..i].iter().any(|other| other.name == port.name),
                "input `{}` is declared twice",
                port.name
            );
        }
        for (i, port) in outputs.iter().enumerate() {
            ensure!(
                !outputs[..i].iter().any(|other| other.name == port.name),
                "output `{}` is declared twice",
                port.name
            );
        }
        for (i, param) in params.iter().enumerate() {
            ensure!(
                !params[..i].iter().any(|other| other.name == param.name),
                "parameter `{}` is declared twice",
                param.name
            );
        }

        let names = |ports: &[Port]| NAMES.intern(ports.iter().map(|port| port.name).collect());
        let info = NodeInfo::new(intern(&kind), intern(&title))
            .category(intern(&category))
            .description(intern(&description))
            .inputs(names(&inputs))
            .outputs(names(&outputs))
            .params(PARAMS.intern(params));
        Ok(Self {
            info,
            inputs,
            outputs,
        })
    }
}

/// `#{ name: "max_results", value: 200, secret: false }`: `value` is the
/// initial value (`default` is a reserved word), and its type is the type of
/// the parameter. Text parameters may list their allowed values in
/// `choices: ["a", "b"]`, `value` being one of them.
fn parse_param(declaration: Dynamic) -> Result<ParamSpec> {
    static CHOICES: SliceTable<&'static str> = SliceTable::new();

    let mut fields = Fields::new(declaration, "parameters")?;
    let name = fields
        .string("name")?
        .context("parameters must have a `name`")?;
    let default = fields
        .take("value")
        .with_context(|| format!("parameter `{name}` must have a `value`"))?;
    let secret = match fields.take("secret") {
        None => false,
        Some(secret) => secret
            .as_bool()
            .map_err(|ty| anyhow::anyhow!("`secret` must be a bool, not `{ty}`"))?,
    };
    let choices = fields
        .array("choices")?
        .into_iter()
        .map(|choice| {
            choice
                .into_string()
                .map_err(|ty| anyhow::anyhow!("`choices` must be strings, not `{ty}`"))
        })
        .collect::<Result<Vec<_>>>()?;
    fields.finish()?;

    let default = if default.is_string() {
        ParamDefault::Text(intern(&default.into_string().unwrap()))
    } else if let Ok(integer) = default.as_int() {
        ParamDefault::Integer(integer)
    } else if let Ok(number) = default.as_float() {
        ParamDefault::Number(number)
    } else if let Ok(flag) = default.as_bool() {
        ParamDefault::Bool(flag)
    } else {
        bail!(
            "the value of `{name}` must be a string, an integer, a float or a bool, not `{}`",
            default.type_name()
        );
    };

    if !choices.is_empty() {
        let ParamDefault::Text(value) = default else {
            bail!("parameter `{name}` has `choices`, so its value must be a string");
        };
        for (i, choice) in choices.iter().enumerate() {
            ensure!(
                !choices[..i].contains(choice),
                "choice `{choice}` of `{name}` is listed twice"
            );
        }
        ensure!(
            choices.iter().any(|choice| choice == value),
            "the value of `{name}` must be one of its `choices`, not `{value}`"
        );
    }
    let choices = CHOICES.intern(choices.iter().map(|choice| intern(choice)).collect());

    Ok(ParamSpec {
        name: intern(&name),
        default,
        secret,
        choices,
    })
}

/// Fields of a declaration map. Unknown fields are rejected by
/// [`Fields::finish`], so that typos are reported.
pub(super) struct Fields {
    map: Map,
    what: &'static str,
}

impl Fields {
    pub(super) fn new(declaration: Dynamic, what: &'static str) -> Result<Self> {
        let ty = declaration.type_name();
        let map = declaration.try_cast::<Map>().with_context(|| {
            format!("{what} must be declared with a map `#{{ .. }}`, not `{ty}`")
        })?;
        Ok(Self { map, what })
    }

    pub(super) fn take(&mut self, key: &str) -> Option<Dynamic> {
        self.map.remove(key).filter(|value| !value.is_unit())
    }

    pub(super) fn string(&mut self, key: &str) -> Result<Option<String>> {
        self.take(key)
            .map(|value| {
                value
                    .into_string()
                    .map_err(|ty| anyhow::anyhow!("`{key}` must be a string, not `{ty}`"))
            })
            .transpose()
    }

    fn array(&mut self, key: &str) -> Result<Array> {
        match self.take(key) {
            None => Ok(Array::new()),
            Some(value) => {
                let ty = value.type_name();
                value
                    .try_cast::<Array>()
                    .with_context(|| format!("`{key}` must be an array, not `{ty}`"))
            }
        }
    }

    pub(super) fn finish(self) -> Result<()> {
        match self.map.keys().next() {
            None => Ok(()),
            Some(key) => bail!("unknown field `{key}` in {}", self.what),
        }
    }
}
