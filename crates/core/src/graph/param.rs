//! Node parameters: values configured on a node instance. The GUI renders an
//! editor for each one automatically. Every parameter is also an optional
//! input of the node: a value arriving there replaces the configured one.

use {
    super::{
        data::{TypeInfo, Value},
        port::{Cardinality, ItemType, PortType},
    },
    serde::{Deserialize, Serialize},
    std::collections::BTreeMap,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ParamValue {
    Text(String),
    Number(f64),
    Integer(i64),
    Bool(bool),
}

impl ParamValue {
    pub fn into_value(self) -> Value {
        match self {
            ParamValue::Text(value) => Value::new(value),
            ParamValue::Number(value) => Value::new(value),
            ParamValue::Integer(value) => Value::new(value),
            ParamValue::Bool(value) => Value::new(value),
        }
    }

    /// The value of a parameter of the same kind as `default`, if `value`
    /// has the parameter's type.
    pub fn from_value(value: &Value, default: ParamDefault) -> Option<Self> {
        if value.type_info() != default.type_info() {
            return None;
        }
        Some(match default {
            ParamDefault::Text(_) => ParamValue::Text(String::clone(&*value.downcast()?)),
            ParamDefault::Number(_) => ParamValue::Number(*value.downcast()?),
            ParamDefault::Integer(_) => ParamValue::Integer(*value.downcast()?),
            ParamDefault::Bool(_) => ParamValue::Bool(*value.downcast()?),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamDefault {
    Text(&'static str),
    Number(f64),
    Integer(i64),
    Bool(bool),
}

impl ParamDefault {
    /// Default editor value for a supported concrete input type.
    pub fn for_type(ty: &TypeInfo) -> Option<Self> {
        [
            ParamDefault::Text(""),
            ParamDefault::Number(0.0),
            ParamDefault::Integer(0),
            ParamDefault::Bool(false),
        ]
        .into_iter()
        .find(|default| default.type_info() == ty)
    }

    /// Default editor value for a port that accepts a supported input type.
    pub fn for_port(port: PortType, binding: Option<&TypeInfo>) -> Option<Self> {
        match port.item {
            ItemType::Concrete(ty) => Self::for_type(ty),
            ItemType::Capability(capability) => [
                ParamDefault::Text(""),
                ParamDefault::Number(0.0),
                ParamDefault::Integer(0),
                ParamDefault::Bool(false),
            ]
            .into_iter()
            .find(|default| default.type_info().has_capability(&capability)),
            ItemType::Generic => binding.and_then(Self::for_type),
        }
    }

    pub fn to_value(self) -> ParamValue {
        match self {
            ParamDefault::Text(v) => ParamValue::Text(v.to_owned()),
            ParamDefault::Number(v) => ParamValue::Number(v),
            ParamDefault::Integer(v) => ParamValue::Integer(v),
            ParamDefault::Bool(v) => ParamValue::Bool(v),
        }
    }

    /// Type of the values of the parameter: `Text`, `Float`, `Integer` or `Bool`.
    pub fn type_info(self) -> &'static TypeInfo {
        match self {
            ParamDefault::Text(_) => TypeInfo::of::<String>(),
            ParamDefault::Number(_) => TypeInfo::of::<f64>(),
            ParamDefault::Integer(_) => TypeInfo::of::<i64>(),
            ParamDefault::Bool(_) => TypeInfo::of::<bool>(),
        }
    }

    /// Type of the input of the parameter.
    pub fn port_type(self) -> PortType {
        PortType {
            item: ItemType::Concrete(self.type_info()),
            cardinality: Cardinality::Optional,
        }
    }
}

/// Declaration of a parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParamSpec {
    pub name: &'static str,
    pub default: ParamDefault,
    /// Hint for editors to mask the value (e.g. API keys).
    pub secret: bool,
    /// The allowed values of a text parameter, which editors offer as a
    /// list; empty for free text. The default must be one of them.
    pub choices: &'static [&'static str],
}

impl ParamSpec {
    pub const fn text(name: &'static str, default: &'static str) -> Self {
        Self::new(name, ParamDefault::Text(default))
    }

    pub const fn number(name: &'static str, default: f64) -> Self {
        Self::new(name, ParamDefault::Number(default))
    }

    pub const fn integer(name: &'static str, default: i64) -> Self {
        Self::new(name, ParamDefault::Integer(default))
    }

    pub const fn bool(name: &'static str, default: bool) -> Self {
        Self::new(name, ParamDefault::Bool(default))
    }

    pub const fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// Restricts a text parameter to `choices`.
    pub const fn choices(mut self, choices: &'static [&'static str]) -> Self {
        self.choices = choices;
        self
    }

    /// Whether `value` is allowed: of the parameter's type and, for a
    /// parameter with choices, one of them.
    pub fn allows(&self, value: &ParamValue) -> bool {
        match value {
            ParamValue::Text(text) if !self.choices.is_empty() => {
                self.choices.contains(&text.as_str())
            }
            value => std::mem::discriminant(value) == std::mem::discriminant(&self.default.to_value()),
        }
    }

    const fn new(name: &'static str, default: ParamDefault) -> Self {
        Self {
            name,
            default,
            secret: false,
            choices: &[],
        }
    }
}

pub type ParamMap = BTreeMap<String, ParamValue>;

/// Parameter values of a running node, falling back to declared defaults.
#[derive(Clone, Debug)]
pub struct Params {
    specs: &'static [ParamSpec],
    values: ParamMap,
}

impl Params {
    pub fn new(specs: &'static [ParamSpec], values: ParamMap) -> Self {
        Self { specs, values }
    }

    /// Declared parameters.
    pub fn specs(&self) -> &'static [ParamSpec] {
        self.specs
    }

    /// The value of the parameter, or its default if unset or not allowed
    /// (e.g. saved before the parameter changed).
    pub fn get(&self, name: &str) -> Option<ParamValue> {
        let spec = self.specs.iter().find(|spec| spec.name == name);
        debug_assert!(spec.is_some(), "undeclared parameter `{name}`");
        let spec = spec?;
        match self.values.get(name) {
            Some(value) if spec.allows(value) => Some(value.clone()),
            _ => Some(spec.default.to_value()),
        }
    }

    pub fn text(&self, name: &str) -> String {
        match self.get(name) {
            Some(ParamValue::Text(v)) => v,
            _ => String::new(),
        }
    }

    pub fn number(&self, name: &str) -> f64 {
        match self.get(name) {
            Some(ParamValue::Number(v)) => v,
            _ => 0.0,
        }
    }

    pub fn integer(&self, name: &str) -> i64 {
        match self.get(name) {
            Some(ParamValue::Integer(v)) => v,
            _ => 0,
        }
    }

    pub fn bool(&self, name: &str) -> bool {
        matches!(self.get(name), Some(ParamValue::Bool(true)))
    }
}
