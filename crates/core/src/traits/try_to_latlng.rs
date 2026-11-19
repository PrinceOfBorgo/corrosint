use {
    crate::graph::Ref,
    google_maps::{LatLng, geocoding::Geocoding, places::Place},
};

pub trait TryToLatLng {
    fn try_to_latlng(&self) -> Option<&LatLng>;
}

impl TryToLatLng for Geocoding {
    fn try_to_latlng(&self) -> Option<&LatLng> {
        Some(&self.geometry.location)
    }
}

impl TryToLatLng for Place {
    fn try_to_latlng(&self) -> Option<&LatLng> {
        self.geometry.as_ref().map(|g| &g.location)
    }
}

impl<C: TryToLatLng + ?Sized> TryToLatLng for Ref<C> {
    fn try_to_latlng(&self) -> Option<&LatLng> {
        (**self).try_to_latlng()
    }
}

crate::capability!(dyn TryToLatLng => "Position");
