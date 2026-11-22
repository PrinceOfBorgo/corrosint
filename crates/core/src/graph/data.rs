//! Runtime representation of the data flowing on wires.
//!
//! * A [`DataType`] is a concrete Rust type that can travel on a wire.
//! * A [`Capability`] is a trait object type (e.g. `dyn Address`) that input
//!   ports can require instead of a concrete type. Every data type declares
//!   which capabilities it provides (see [`data_type!`](crate::data_type)).
//! * Types declared at runtime (e.g. by scripts) share one Rust type and are
//!   told apart by name, see [`TypeInfo::named`].
//! * A [`Value`] is a type-erased, cheaply clonable instance of a data type.
//! * A [`Ref<C>`] is a [`Value`] viewed through capability `C`.

use std::{
    any::{Any, TypeId},
    collections::HashMap,
    fmt,
    ops::Deref,
    sync::{Arc, Mutex, OnceLock, RwLock},
};

type AnyData = dyn Any + Send + Sync;

/// Converts an erased value into a reference to capability `C`.
pub type Caster<C> = for<'a> fn(&'a AnyData) -> &'a C;

/// A trait object type that input ports may require (e.g. `dyn Address`).
///
/// Declare new capabilities with [`capability!`](crate::capability).
pub trait Capability: 'static {
    const NAME: &'static str;
}

/// A concrete type that can flow on a wire.
///
/// Implement it with [`data_type!`](crate::data_type).
pub trait DataType: Any + Send + Sync {
    /// Human readable, unique name (also used by the GUI to pick colors).
    const NAME: &'static str;

    /// Capabilities provided by this type.
    fn capabilities() -> Vec<CapabilityImpl>;
}

/// Static description of a capability.
#[derive(Clone, Copy, Debug)]
pub struct CapabilityInfo {
    pub id: TypeId,
    pub name: &'static str,
}

impl CapabilityInfo {
    pub fn of<C: Capability + ?Sized>() -> Self {
        Self {
            id: TypeId::of::<C>(),
            name: C::NAME,
        }
    }
}

impl PartialEq for CapabilityInfo {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for CapabilityInfo {}

/// A capability provided by a concrete data type, with the function that
/// performs the conversion.
pub struct CapabilityImpl {
    info: CapabilityInfo,
    caster: Box<dyn Any + Send + Sync>,
}

impl CapabilityImpl {
    pub fn new<C: Capability + ?Sized>(caster: Caster<C>) -> Self {
        Self {
            info: CapabilityInfo::of::<C>(),
            caster: Box::new(caster),
        }
    }

    pub fn info(&self) -> CapabilityInfo {
        self.info
    }
}

/// Static description of a concrete data type. Types are equal when both
/// their Rust type and their name are.
pub struct TypeInfo {
    id: TypeId,
    name: &'static str,
    capabilities: Vec<CapabilityImpl>,
}

impl TypeInfo {
    pub fn of<T: DataType>() -> &'static TypeInfo {
        static CACHE: OnceLock<RwLock<HashMap<TypeId, &'static TypeInfo>>> = OnceLock::new();

        let cache = CACHE.get_or_init(Default::default);
        let id = TypeId::of::<T>();
        if let Some(info) = cache.read().unwrap().get(&id) {
            return info;
        }
        cache.write().unwrap().entry(id).or_insert_with(|| {
            Box::leak(Box::new(TypeInfo {
                id,
                name: T::NAME,
                capabilities: T::capabilities(),
            }))
        })
    }

    /// Type declared at runtime: values are Rust `T`s, but the type is
    /// identified by `name`. `capabilities` must cast to `T`.
    ///
    /// Declarations are leaked, once per distinct name and capability set, so
    /// that re-declaring an unchanged type (e.g. when scripts are reloaded)
    /// does not allocate.
    pub fn named<T: Any + Send + Sync>(
        name: &str,
        capabilities: Vec<CapabilityImpl>,
    ) -> &'static TypeInfo {
        static DECLARED: Mutex<Vec<&'static TypeInfo>> = Mutex::new(Vec::new());

        let id = TypeId::of::<T>();
        let mut declared = DECLARED.lock().unwrap();
        let existing = declared.iter().copied().find(|info| {
            info.id == id
                && info.name == name
                && info.capabilities().eq(capabilities.iter().map(CapabilityImpl::info))
        });
        existing.unwrap_or_else(|| {
            let info: &'static TypeInfo = Box::leak(Box::new(TypeInfo {
                id,
                name: Box::leak(name.into()),
                capabilities,
            }));
            declared.push(info);
            info
        })
    }

    pub fn id(&self) -> TypeId {
        self.id
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn capabilities(&self) -> impl Iterator<Item = CapabilityInfo> + '_ {
        self.capabilities.iter().map(CapabilityImpl::info)
    }

    pub fn has_capability(&self, capability: &CapabilityInfo) -> bool {
        self.capabilities.iter().any(|c| c.info == *capability)
    }

    fn caster<C: Capability + ?Sized>(&self) -> Option<Caster<C>> {
        let id = TypeId::of::<C>();
        self.capabilities
            .iter()
            .find(|c| c.info.id == id)
            .and_then(|c| c.caster.downcast_ref::<Caster<C>>().copied())
    }
}

impl PartialEq for TypeInfo {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.name == other.name
    }
}

impl Eq for TypeInfo {}

impl fmt::Debug for TypeInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// A type-erased value of some [`DataType`].
#[derive(Clone)]
pub struct Value {
    data: Arc<AnyData>,
    ty: &'static TypeInfo,
}

impl Value {
    pub fn new<T: DataType>(value: T) -> Self {
        Self {
            data: Arc::new(value),
            ty: TypeInfo::of::<T>(),
        }
    }

    /// A value of a type declared with [`TypeInfo::named`].
    ///
    /// # Panics
    ///
    /// If `ty` does not describe Rust type `T`.
    pub fn with_type<T: Any + Send + Sync>(value: T, ty: &'static TypeInfo) -> Self {
        assert_eq!(ty.id, TypeId::of::<T>(), "`{}` is not this Rust type", ty.name);
        Self {
            data: Arc::new(value),
            ty,
        }
    }

    pub fn type_info(&self) -> &'static TypeInfo {
        self.ty
    }

    pub fn downcast<T: Any + Send + Sync>(&self) -> Option<Arc<T>> {
        Arc::clone(&self.data).downcast::<T>().ok()
    }

    pub fn view<C: Capability + ?Sized>(&self) -> Option<Ref<C>> {
        self.ty.caster::<C>().map(|cast| Ref {
            value: self.clone(),
            cast,
        })
    }

    /// Text representation, if the type provides `dyn Display`.
    pub fn display(&self) -> Option<String> {
        self.view::<dyn fmt::Display>().map(|v| (*v).to_string())
    }
}

impl fmt::Debug for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.display() {
            Some(text) => write!(f, "{}({text:?})", self.ty.name),
            None => write!(f, "{}(..)", self.ty.name),
        }
    }
}

/// A [`Value`] seen through capability `C`. Dereferences to `C`.
pub struct Ref<C: ?Sized + 'static> {
    value: Value,
    cast: Caster<C>,
}

impl<C: ?Sized + 'static> Ref<C> {
    pub fn value(&self) -> &Value {
        &self.value
    }
}

impl<C: ?Sized + 'static> Clone for Ref<C> {
    fn clone(&self) -> Self {
        Self {
            value: self.value.clone(),
            cast: self.cast,
        }
    }
}

impl<C: ?Sized + 'static> Deref for Ref<C> {
    type Target = C;

    fn deref(&self) -> &C {
        (self.cast)(&*self.value.data)
    }
}

/// Displays the underlying value whatever capability it is seen through
/// (`<type name>` if its type does not provide `dyn Display`).
impl<C: ?Sized + 'static> fmt::Display for Ref<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.value.view::<dyn fmt::Display>() {
            Some(display) => fmt::Display::fmt(&*display, f),
            None => write!(f, "<{}>", self.value.type_info().name()),
        }
    }
}

impl<C: ?Sized + 'static> fmt::Debug for Ref<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.value.fmt(f)
    }
}

/// Declares a trait object type as a [`Capability`] usable by input ports.
///
/// ```ignore
/// capability!(dyn Address => "Address");
/// ```
#[macro_export]
macro_rules! capability {
    ($cap:ty => $name:literal) => {
        impl $crate::graph::Capability for $cap {
            const NAME: &'static str = $name;
        }

        impl $crate::graph::InputItem for $cap {
            type Item = $crate::graph::Ref<$cap>;

            fn item_type() -> $crate::graph::ItemType {
                $crate::graph::ItemType::Capability($crate::graph::CapabilityInfo::of::<$cap>())
            }

            fn extract(value: $crate::graph::Value) -> ::anyhow::Result<Self::Item> {
                let ty = value.type_info().name();
                value
                    .view::<$cap>()
                    .ok_or_else(|| ::anyhow::anyhow!("`{ty}` does not provide `{}`", $name))
            }
        }
    };
}

/// Declares a concrete type as a [`DataType`] together with the capabilities
/// it provides.
///
/// ```ignore
/// data_type!(PagineBiancheResult => "Pagine Bianche result": dyn Display, dyn Address);
/// ```
#[macro_export]
macro_rules! data_type {
    ($ty:ty => $name:literal $(: $($cap:ty),+ $(,)?)?) => {
        impl $crate::graph::DataType for $ty {
            const NAME: &'static str = $name;

            fn capabilities() -> ::std::vec::Vec<$crate::graph::CapabilityImpl> {
                ::std::vec![$($(
                    $crate::graph::CapabilityImpl::new::<$cap>(|value| {
                        value
                            .downcast_ref::<$ty>()
                            .expect("capability caster called with a value of another type")
                    }),
                )+)?]
            }
        }
    };
}
