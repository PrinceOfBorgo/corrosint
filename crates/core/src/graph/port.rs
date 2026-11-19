//! Port descriptors derived from Rust types.
//!
//! A node declares its ports as tuples of markers, for example
//! `type Inputs = (One<Client>, Many<dyn Address>);`. The markers produce both
//! the runtime [`PortType`] used for connection checks and the typed values
//! handed to [`Node::run`](super::Node::run).

use {
    super::data::{CapabilityInfo, DataType, TypeInfo, Value},
    anyhow::{Context as _, Result, anyhow, bail},
    std::{marker::PhantomData, sync::Arc},
};

/// Exactly one value. Accepts a single wire from a `One` output.
pub struct One<T: ?Sized>(PhantomData<T>);

/// Zero or one value. Accepts at most a single wire from a `One` output.
pub struct Opt<T: ?Sized>(PhantomData<T>);

/// Any number of values. Accepts many wires (values are concatenated) from
/// both `One` and `Many` outputs.
pub struct Many<T: ?Sized>(PhantomData<T>);

/// Type variable shared by every `Generic` port of the same node: outputs
/// take the type of whatever is connected to the generic inputs.
pub struct Generic;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cardinality {
    One,
    Optional,
    Many,
}

/// What a port carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemType {
    /// A specific data type.
    Concrete(&'static TypeInfo),
    /// Any data type that provides the capability (inputs only).
    Capability(CapabilityInfo),
    /// The node's type variable.
    Generic,
}

impl ItemType {
    pub fn name(&self) -> &'static str {
        match self {
            ItemType::Concrete(ty) => ty.name(),
            ItemType::Capability(cap) => cap.name,
            ItemType::Generic => "T",
        }
    }
}

/// Runtime description of a port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortType {
    pub item: ItemType,
    pub cardinality: Cardinality,
}

impl std::fmt::Display for PortType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let item = match self.item {
            ItemType::Capability(cap) => format!("impl {}", cap.name),
            item => item.name().to_owned(),
        };
        match self.cardinality {
            Cardinality::One => write!(f, "{item}"),
            Cardinality::Optional => write!(f, "Option<{item}>"),
            Cardinality::Many => write!(f, "[{item}]"),
        }
    }
}

/// A port as seen by the graph: name and type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortSpec {
    pub name: &'static str,
    pub ty: PortType,
}

/// Value produced by an output port.
#[derive(Clone, Debug)]
pub enum PortValue {
    One(Value),
    Many(Vec<Value>),
}

impl PortValue {
    pub fn values(&self) -> &[Value] {
        match self {
            PortValue::One(value) => std::slice::from_ref(value),
            PortValue::Many(values) => values,
        }
    }
}

/// Item types that input ports can request: concrete data types, capabilities
/// (implemented by [`capability!`](crate::capability)) and [`Generic`].
pub trait InputItem: 'static {
    type Item: Send + Sync + 'static;

    fn item_type() -> ItemType;
    fn extract(value: Value) -> Result<Self::Item>;
}

impl<T: DataType> InputItem for T {
    type Item = Arc<T>;

    fn item_type() -> ItemType {
        ItemType::Concrete(TypeInfo::of::<T>())
    }

    fn extract(value: Value) -> Result<Arc<T>> {
        let got = value.type_info().name();
        value
            .downcast::<T>()
            .ok_or_else(|| anyhow!("expected `{}`, got `{got}`", T::NAME))
    }
}

impl InputItem for Generic {
    type Item = Value;

    fn item_type() -> ItemType {
        ItemType::Generic
    }

    fn extract(value: Value) -> Result<Value> {
        Ok(value)
    }
}

/// Item types that output ports can produce: concrete data types and
/// [`Generic`] (capabilities are not concrete enough to be produced).
pub trait OutputItem: 'static {
    type Item: Send + 'static;

    fn item_type() -> ItemType;
    fn wrap(item: Self::Item) -> Value;
}

impl<T: DataType> OutputItem for T {
    type Item = T;

    fn item_type() -> ItemType {
        ItemType::Concrete(TypeInfo::of::<T>())
    }

    fn wrap(item: T) -> Value {
        Value::new(item)
    }
}

impl OutputItem for Generic {
    type Item = Value;

    fn item_type() -> ItemType {
        ItemType::Generic
    }

    fn wrap(item: Value) -> Value {
        item
    }
}

pub trait InputPort {
    type Value: Send + 'static;

    fn port_type() -> PortType;
    /// `values` are all the values arriving through the wires connected to the port.
    fn extract(values: Vec<Value>) -> Result<Self::Value>;
}

impl<I: InputItem + ?Sized> InputPort for One<I> {
    type Value = I::Item;

    fn port_type() -> PortType {
        PortType {
            item: I::item_type(),
            cardinality: Cardinality::One,
        }
    }

    fn extract(values: Vec<Value>) -> Result<Self::Value> {
        match <[Value; 1]>::try_from(values) {
            Ok([value]) => I::extract(value),
            Err(values) if values.is_empty() => bail!("not connected"),
            Err(values) => bail!("expected one value, got {}", values.len()),
        }
    }
}

impl<I: InputItem + ?Sized> InputPort for Opt<I> {
    type Value = Option<I::Item>;

    fn port_type() -> PortType {
        PortType {
            item: I::item_type(),
            cardinality: Cardinality::Optional,
        }
    }

    fn extract(values: Vec<Value>) -> Result<Self::Value> {
        match <[Value; 1]>::try_from(values) {
            Ok([value]) => I::extract(value).map(Some),
            Err(values) if values.is_empty() => Ok(None),
            Err(values) => bail!("expected at most one value, got {}", values.len()),
        }
    }
}

impl<I: InputItem + ?Sized> InputPort for Many<I> {
    type Value = Vec<I::Item>;

    fn port_type() -> PortType {
        PortType {
            item: I::item_type(),
            cardinality: Cardinality::Many,
        }
    }

    fn extract(values: Vec<Value>) -> Result<Self::Value> {
        values.into_iter().map(I::extract).collect()
    }
}

pub trait OutputPort {
    type Value: Send + 'static;

    fn port_type() -> PortType;
    fn wrap(value: Self::Value) -> PortValue;
}

impl<O: OutputItem> OutputPort for One<O> {
    type Value = O::Item;

    fn port_type() -> PortType {
        PortType {
            item: O::item_type(),
            cardinality: Cardinality::One,
        }
    }

    fn wrap(value: Self::Value) -> PortValue {
        PortValue::One(O::wrap(value))
    }
}

impl<O: OutputItem> OutputPort for Many<O> {
    type Value = Vec<O::Item>;

    fn port_type() -> PortType {
        PortType {
            item: O::item_type(),
            cardinality: Cardinality::Many,
        }
    }

    fn wrap(value: Self::Value) -> PortValue {
        PortValue::Many(value.into_iter().map(O::wrap).collect())
    }
}

/// A tuple of [`InputPort`]s.
pub trait InputSet {
    type Values: Send + 'static;
    const LEN: usize;

    fn port_types() -> Vec<PortType>;
    /// `values[i]` holds the values arriving at input `i`.
    fn extract(values: Vec<Vec<Value>>, names: &[&str]) -> Result<Self::Values>;
}

/// A tuple of [`OutputPort`]s.
pub trait OutputSet {
    type Values: Send + 'static;
    const LEN: usize;

    fn port_types() -> Vec<PortType>;
    fn wrap(values: Self::Values) -> Vec<PortValue>;
}

macro_rules! impl_port_sets {
    ($($P:ident),*) => {
        impl<$($P: InputPort),*> InputSet for ($($P,)*) {
            type Values = ($($P::Value,)*);
            const LEN: usize = 0 $(+ { let _ = stringify!($P); 1 })*;

            fn port_types() -> Vec<PortType> {
                vec![$($P::port_type()),*]
            }

            #[allow(unused_variables, unused_mut, unused_assignments)]
            fn extract(values: Vec<Vec<Value>>, names: &[&str]) -> Result<Self::Values> {
                let mut values = values.into_iter();
                let mut index = 0;
                Ok(($({
                    let value = $P::extract(values.next().unwrap_or_default())
                        .with_context(|| format!("input `{}`", names.get(index).unwrap_or(&"?")))?;
                    index += 1;
                    value
                },)*))
            }
        }

        impl<$($P: OutputPort),*> OutputSet for ($($P,)*) {
            type Values = ($($P::Value,)*);
            const LEN: usize = 0 $(+ { let _ = stringify!($P); 1 })*;

            fn port_types() -> Vec<PortType> {
                vec![$($P::port_type()),*]
            }

            #[allow(non_snake_case)]
            fn wrap(values: Self::Values) -> Vec<PortValue> {
                let ($($P,)*) = values;
                vec![$($P::wrap($P)),*]
            }
        }
    };
}

impl_port_sets!();
impl_port_sets!(A);
impl_port_sets!(A, B);
impl_port_sets!(A, B, C);
impl_port_sets!(A, B, C, D);
impl_port_sets!(A, B, C, D, E);
impl_port_sets!(A, B, C, D, E, F);
impl_port_sets!(A, B, C, D, E, F, G);
impl_port_sets!(A, B, C, D, E, F, G, H);
