use {
    crate::{Address, TryToLatLng},
    google_maps::{geocoding::Geocoding, LatLng},
};

#[derive(Debug, Clone)]
pub struct AddressLocatorResult<InputInfo: Address> {
    pub(super) info: InputInfo,
    pub(super) geocode: Geocoding,
}

impl<InputInfo: Address> std::fmt::Display for AddressLocatorResult<InputInfo> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let LatLng { lat, lng } = self.geocode.geometry.location;
        write!(f, "{}\n\t({lat}, {lng})", self.info)
    }
}

impl<InputInfo: Address> TryToLatLng for AddressLocatorResult<InputInfo> {
    fn try_to_latlng(&self) -> Option<&LatLng> {
        self.geocode.try_to_latlng()
    }
}
