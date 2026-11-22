use {crate::graph::Ref, serde::Serialize};

/// Geographic coordinates, in degrees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct LatLng {
    pub lat: f64,
    pub lng: f64,
}

impl LatLng {
    /// `None` if the coordinates are out of range.
    pub fn new(lat: f64, lng: f64) -> Option<Self> {
        ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lng))
            .then_some(Self { lat, lng })
    }
}

pub trait TryToLatLng {
    fn try_to_latlng(&self) -> Option<&LatLng>;
}

impl<C: TryToLatLng + ?Sized> TryToLatLng for Ref<C> {
    fn try_to_latlng(&self) -> Option<&LatLng> {
        (**self).try_to_latlng()
    }
}

crate::capability!(dyn TryToLatLng => "Position");
