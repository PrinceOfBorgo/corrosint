//! Record types: data types declared by scripts.

use {
    super::declaration::{Fields, is_builtin_type},
    crate::{
        Address, LatLng, Phone, TryToLatLng,
        graph::{CapabilityImpl, TypeInfo, Value},
    },
    anyhow::{Context as _, Result, anyhow, bail, ensure},
    rhai::{AST, Array, Dynamic, Engine, FnPtr, Map},
    std::{fmt, sync::Arc},
};

const CAST: &str = "capability caster called with a value of another type";

/// A value produced by a script: its fields plus the capabilities computed,
/// when it was produced, by the functions of its type declaration.
#[derive(Clone)]
pub(super) struct Record {
    pub(super) fields: Map,
    display: Option<String>,
    address: Option<String>,
    position: Option<LatLng>,
    phones: Vec<String>,
}

impl fmt::Display for Record {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display.as_deref().unwrap_or_default())
    }
}

impl Address for Record {
    fn address(&self) -> &str {
        self.address.as_deref().unwrap_or_default()
    }
}

impl TryToLatLng for Record {
    fn try_to_latlng(&self) -> Option<&LatLng> {
        self.position.as_ref()
    }
}

impl Phone for Record {
    fn phones(&self) -> &[String] {
        &self.phones
    }
}

/// A record type, declared in `types()` as
/// `#{ name: "..", display: |r| .., address: |r| .., position: |r| .., phones: |r| .. }`.
/// Each function is optional and gives the type the matching capability
/// (`phones` gives `Phone`).
pub(super) struct RecordType {
    info: &'static TypeInfo,
    /// Script declaring the type, where its functions live.
    ast: Arc<AST>,
    display: Option<FnPtr>,
    address: Option<FnPtr>,
    position: Option<FnPtr>,
    phones: Option<FnPtr>,
}

impl RecordType {
    pub(super) fn declare(declaration: Dynamic, ast: &Arc<AST>) -> Result<Self> {
        let mut fields = Fields::new(declaration, "types")?;
        let name = fields.string("name")?.context("types must have a `name`")?;
        ensure!(!name.trim().is_empty(), "type names cannot be empty");
        ensure!(!is_builtin_type(&name), "`{name}` is a built-in type");
        ensure!(
            name != "T" && !name.starts_with("impl ") && !name.contains(['[', ']', '<', '>']),
            "`{name}` is not a valid type name"
        );

        let mut function = |key: &str| -> Result<Option<FnPtr>> {
            fields
                .take(key)
                .map(|value| {
                    let ty = value.type_name();
                    value.try_cast::<FnPtr>().with_context(|| {
                        format!("`{key}` of `{name}` must be a function like `|r| ..`, not `{ty}`")
                    })
                })
                .transpose()
        };
        let display = function("display")?;
        let address = function("address")?;
        let position = function("position")?;
        let phones = function("phones")?;
        fields.finish()?;

        let mut capabilities = Vec::new();
        if display.is_some() {
            capabilities.push(CapabilityImpl::new::<dyn fmt::Display>(|value| {
                value.downcast_ref::<Record>().expect(CAST)
            }));
        }
        if address.is_some() {
            capabilities.push(CapabilityImpl::new::<dyn Address>(|value| {
                value.downcast_ref::<Record>().expect(CAST)
            }));
        }
        if position.is_some() {
            capabilities.push(CapabilityImpl::new::<dyn TryToLatLng>(|value| {
                value.downcast_ref::<Record>().expect(CAST)
            }));
        }
        if phones.is_some() {
            capabilities.push(CapabilityImpl::new::<dyn Phone>(|value| {
                value.downcast_ref::<Record>().expect(CAST)
            }));
        }

        Ok(Self {
            info: TypeInfo::named::<Record>(&name, capabilities),
            ast: Arc::clone(ast),
            display,
            address,
            position,
            phones,
        })
    }

    pub(super) fn name(&self) -> &'static str {
        self.info.name()
    }

    pub(super) fn info(&self) -> &'static TypeInfo {
        self.info
    }

    /// A value of this type with the given fields.
    pub(super) fn make(&self, engine: &Engine, fields: Map) -> Result<Value> {
        let call = |function: &FnPtr, capability: &str| {
            function
                .call::<Dynamic>(engine, &self.ast, (fields.clone(),))
                .map_err(|error| anyhow!("`{capability}` of `{}`: {error}", self.name()))
        };
        let text = |function: &Option<FnPtr>, capability| {
            function
                .as_ref()
                .map(|function| call(function, capability).map(to_text))
                .transpose()
        };

        let display = text(&self.display, "display")?;
        let address = text(&self.address, "address")?;
        let position = match &self.position {
            None => None,
            Some(function) => position(call(function, "position")?)
                .with_context(|| format!("`position` of `{}`", self.name()))?,
        };
        let phones = match &self.phones {
            None => Vec::new(),
            Some(function) => phones(call(function, "phones")?)
                .with_context(|| format!("`phones` of `{}`", self.name()))?,
        };

        let record = Record {
            fields,
            display,
            address,
            position,
            phones,
        };
        Ok(Value::with_type(record, self.info))
    }
}

fn to_text(value: Dynamic) -> String {
    if value.is_unit() {
        String::new()
    } else if value.is_string() {
        value.into_string().unwrap()
    } else {
        value.to_string()
    }
}

/// A phone number, an array of them, or `()` for none. Blank numbers are
/// dropped.
fn phones(value: Dynamic) -> Result<Vec<String>> {
    let numbers = if value.is_unit() {
        Array::new()
    } else if value.is_array() {
        value.cast::<Array>()
    } else if value.is_string() {
        vec![value]
    } else {
        bail!(
            "expected a phone number, an array of them or `()`, got `{}`",
            value.type_name()
        );
    };
    let mut phones = Vec::new();
    for number in numbers {
        let ty = number.type_name();
        let number = number
            .into_string()
            .map_err(|_| anyhow!("phone numbers must be strings, not `{ty}`"))?;
        if !number.trim().is_empty() {
            phones.push(number);
        }
    }
    Ok(phones)
}

/// `#{ lat: .., lng: .. }`, or `()` for no position.
pub(super) fn position(value: Dynamic) -> Result<Option<LatLng>> {
    if value.is_unit() {
        return Ok(None);
    }
    let ty = value.type_name();
    let Some(map) = value.try_cast::<Map>() else {
        bail!("expected `#{{ lat: .., lng: .. }}` or `()`, got `{ty}`");
    };
    let coordinate = |key: &str| -> Result<f64> {
        let value = map
            .get(key)
            .with_context(|| format!("the position has no `{key}`"))?;
        value
            .as_float()
            .or_else(|_| value.as_int().map(|value| value as f64))
            .map_err(|ty| anyhow!("`{key}` must be a number, not `{ty}`"))
    };
    let (lat, lng) = (coordinate("lat")?, coordinate("lng")?);
    LatLng::new(lat, lng)
        .with_context(|| format!("({lat}, {lng}) is not a valid position"))
        .map(Some)
}
