//! Native data types that can travel on graph wires, with their capabilities.
//! Declare each type exactly once; nodes and the GUI pick them up automatically.
//!
//! Record types produced by scripts are declared in the scripts themselves
//! (see [`crate::script`]).

use {crate::Address, crate::data_type, std::fmt::Display};

data_type!(String => "Text": dyn Display, dyn Address);
data_type!(i64 => "Integer": dyn Display);
data_type!(f64 => "Float": dyn Display);
data_type!(bool => "Bool": dyn Display);
