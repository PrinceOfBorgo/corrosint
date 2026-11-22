//! Generic, frontend-independent node graph.
//!
//! Node types are usually defined by scripts (see [`crate::script`]): the
//! graph only sees their signatures and a [`NodeRunner`].
//!
//! # Adding a native node
//!
//! 1. If it produces a new data type, declare it once with
//!    [`data_type!`](crate::data_type), listing the capabilities it provides
//!    (e.g. `dyn Display`, `dyn Address`, `dyn TryToLatLng`).
//! 2. Implement [`Node`]: the `Inputs`/`Outputs` tuples define the ports.
//!    Inputs may require a concrete type (`One<String>`), a capability
//!    (`Many<dyn Address>`) or the node's type variable (`Many<Generic>`).
//! 3. Register it in a [`Registry`].
//!
//! Frontends (the GUI) discover node types from the [`Registry`] and validate
//! connections with the [`TypeChecker`], so no per-node GUI code is needed.
//!
//! New capabilities are declared with [`capability!`](crate::capability).

mod data;
mod exec;
mod node;
mod param;
mod port;
mod registry;
mod typing;

#[cfg(test)]
mod tests;

pub use {
    data::{Capability, CapabilityImpl, CapabilityInfo, Caster, DataType, Ref, TypeInfo, Value},
    exec::{Graph, NodeEvent, NodeResult, OutputPreview, execute},
    node::{
        BoxFuture, Context, InputsOf, Node, NodeInfo, NodeInstance, NodeRunner, NodeType,
        OutputsOf,
    },
    param::{ParamDefault, ParamMap, ParamSpec, ParamValue, Params},
    port::{
        Cardinality, Generic, InputItem, InputPort, InputSet, ItemType, Many, One, Opt,
        OutputItem, OutputPort, OutputSet, PortSpec, PortType, PortValue,
    },
    registry::Registry,
    typing::{
        Compat, GraphView, OutputType, Pin, TypeChecker, Wire, accepts, compatible_input,
        compatible_output,
    },
};

crate::capability!(dyn std::fmt::Display => "Display");
