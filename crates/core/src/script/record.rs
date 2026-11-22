//! Record types: data types declared by scripts.

use {
    super::declaration::{Fields, is_builtin_type},
    crate::{
        Address, LatLng, TryToLatLng,
        graph::{CapabilityImpl, TypeInfo, Value},
    },
    anyhow::{Context as _, Result, anyhow, bail, ensure},
    rhai::{AST, Dynamic, Engine, FnPtr, Map},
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

/// A record type, declared in `types()` as
/// `#{ name: "..", display: |r| .., address: |r| .., position: |r| .. }`.
/// Each function is optional and gives the type the matching capability.
pub(super) struct RecordType {
    info: &'static TypeInfo,
    /// Script declaring the type, where its functions live.
    ast: Arc<AST>,
    display: Option<FnPtr>,
    address: Option<FnPtr>,
    position: Option<FnPtr>,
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

        Ok(Self {
            info: TypeInfo::named::<Record>(&name, capabilities),
            ast: Arc::clone(ast),
            display,
            address,
            position,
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

        let record = Record {
            fields,
            display,
            address,
            position,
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
