//! Data types that can travel on graph wires, with their capabilities.
//! Declare each type exactly once; nodes and the GUI pick them up automatically.

use {
    crate::{
        Address, TryToLatLng, address_locator::LocatedAddress, data_type,
        localities::LocalitiesResult, pagine_bianche::PagineBiancheResult,
    },
    std::fmt::Display,
};

data_type!(String => "Text": dyn Display, dyn Address);
data_type!(google_maps::Client => "Google Maps client");
data_type!(PagineBiancheResult => "Pagine Bianche result": dyn Display, dyn Address);
data_type!(LocalitiesResult => "Locality": dyn Display, dyn TryToLatLng);
data_type!(LocatedAddress => "Located address": dyn Display, dyn TryToLatLng);
