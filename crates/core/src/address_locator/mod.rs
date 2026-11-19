mod address_locator_engine;
mod address_locator_error;
mod address_locator_result;

pub use address_locator_engine::AddressLocatorEngine;
pub use address_locator_error::AddressLocatorError;
pub use address_locator_result::AddressLocatorResult;

/// Result of locating addresses coming from any `dyn Address` value.
pub type LocatedAddress = AddressLocatorResult<crate::graph::Ref<dyn crate::Address>>;
