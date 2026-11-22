//! Node parameters: values configured on a node instance (not received
//! through wires). The GUI renders an editor for each one automatically.

use {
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamDefault {
    Text(&'static str),
    Number(f64),
    Integer(i64),
    Bool(bool),
}

impl ParamDefault {
    pub fn to_value(self) -> ParamValue {
        match self {
            ParamDefault::Text(v) => ParamValue::Text(v.to_owned()),
            ParamDefault::Number(v) => ParamValue::Number(v),
            ParamDefault::Integer(v) => ParamValue::Integer(v),
            ParamDefault::Bool(v) => ParamValue::Bool(v),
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

    const fn new(name: &'static str, default: ParamDefault) -> Self {
        Self {
            name,
            default,
            secret: false,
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

    pub fn get(&self, name: &str) -> Option<ParamValue> {
        let spec = self.specs.iter().find(|spec| spec.name == name);
        debug_assert!(spec.is_some(), "undeclared parameter `{name}`");
        let default = spec?.default.to_value();
        match self.values.get(name) {
            Some(value) if std::mem::discriminant(value) == std::mem::discriminant(&default) => {
                Some(value.clone())
            }
            _ => Some(default),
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
