//! Graph values handed to scripts.

use {
    super::{ScriptResult, record::Record},
    crate::{Address, Phone, TryToLatLng, graph::Value},
    rhai::{Array, Dynamic, Engine, Map},
};

/// A graph value seen by a script. It keeps its type, so that it can be
/// passed on unchanged (e.g. by generic nodes), and gives access to its
/// capabilities and fields:
///
/// * `${item}` / `item.to_string()`: its text (`Display`);
/// * `item.address()`: its address (`Address`);
/// * `item.position()`: `#{ lat, lng }` or `()` (`Position`);
/// * `item.phones()`: array of phone numbers (`Phone`);
/// * `item.type_name()`: the name of its type;
/// * `item.field` / `item["field"]` / `item.fields()`: fields of a record.
#[derive(Clone)]
pub(super) struct Item(pub(super) Value);

impl Item {
    fn type_name(&self) -> &'static str {
        self.0.type_info().name()
    }

    fn text(&self) -> String {
        self.0
            .display()
            .unwrap_or_else(|| format!("<{}>", self.type_name()))
    }

    fn missing(&self, capability: &str) -> Box<rhai::EvalAltResult> {
        format!("`{}` does not provide `{capability}`", self.type_name()).into()
    }

    fn fields(&self) -> ScriptResult<Map> {
        match self.0.downcast::<Record>() {
            Some(record) => Ok(record.fields.clone()),
            None => Err(format!("`{}` has no fields", self.type_name()).into()),
        }
    }
}

pub(super) fn register(engine: &mut Engine) {
    engine
        .register_type_with_name::<Item>("Item")
        .register_fn("to_string", |item: &mut Item| item.text())
        .register_fn("to_debug", |item: &mut Item| {
            format!("{}({:?})", item.type_name(), item.text())
        })
        .register_fn("type_name", |item: &mut Item| item.type_name().to_owned())
        .register_fn("address", |item: &mut Item| -> ScriptResult<String> {
            let address = item
                .0
                .view::<dyn Address>()
                .ok_or_else(|| item.missing("Address"))?;
            Ok(address.address().to_owned())
        })
        .register_fn("position", |item: &mut Item| -> ScriptResult<Dynamic> {
            let position = item
                .0
                .view::<dyn TryToLatLng>()
                .ok_or_else(|| item.missing("Position"))?;
            Ok(match position.try_to_latlng() {
                Some(latlng) => {
                    let mut map = Map::new();
                    map.insert("lat".into(), latlng.lat.into());
                    map.insert("lng".into(), latlng.lng.into());
                    map.into()
                }
                None => Dynamic::UNIT,
            })
        })
        .register_fn("phones", |item: &mut Item| -> ScriptResult<Array> {
            let phones = item
                .0
                .view::<dyn Phone>()
                .ok_or_else(|| item.missing("Phone"))?;
            Ok(phones.phones().iter().cloned().map(Dynamic::from).collect())
        })
        .register_fn("fields", |item: &mut Item| item.fields())
        .register_indexer_get(|item: &mut Item, name: &str| -> ScriptResult<Dynamic> {
            item.fields()?
                .remove(name)
                .ok_or_else(|| format!("`{}` has no field `{name}`", item.type_name()).into())
        });
}
