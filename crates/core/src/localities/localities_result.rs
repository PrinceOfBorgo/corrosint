use {
    crate::TryToLatLng,
    google_maps::{LatLng, places::Place},
};

#[derive(Debug, Clone)]
pub struct LocalitiesResult {
    pub(super) place: Place,
}

impl LocalitiesResult {
    pub fn place(&self) -> &Place {
        &self.place
    }
}

impl TryToLatLng for LocalitiesResult {
    fn try_to_latlng(&self) -> Option<&LatLng> {
        self.place().try_to_latlng()
    }
}

impl std::fmt::Display for LocalitiesResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = self.place().name.to_owned().unwrap_or(String::from("N/A"));
        write!(f, "{name}")
    }
}
