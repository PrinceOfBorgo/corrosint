//! Built-in nodes. Each node is a thin adapter around an engine.

mod flow;
mod google;
mod search;
mod sinks;
mod sources;

pub use {
    flow::Select,
    google::{AddressLocator, GoogleClient, Localities},
    search::PagineBianche,
    sinks::{Log, PlotMarkers, WebSearch},
    sources::Text,
};

use crate::graph::Registry;

/// Every built-in node type. Registering a node here is all it takes to make
/// it available in the frontends.
pub fn registry() -> Registry {
    let mut registry = Registry::new();
    registry
        .register(Text)
        .register(GoogleClient)
        .register(PagineBianche)
        .register(AddressLocator)
        .register(Localities)
        .register(Select)
        .register(Log)
        .register(PlotMarkers)
        .register(WebSearch);
    registry
}
