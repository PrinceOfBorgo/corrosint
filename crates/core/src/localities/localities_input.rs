use {
    google_maps::LatLng,
    uom::si::{f64::Length, length::meter},
};

#[derive(Debug)]
pub struct LocalitiesInput {
    pub(super) center: LatLng,
    pub(super) min_radius: Length,
    pub(super) max_radius: Length,
}

impl LocalitiesInput {
    pub fn new(center: LatLng, min_radius: Length, max_radius: Length) -> Self {
        Self {
            center,
            min_radius,
            max_radius,
        }
    }

    pub fn from_max_radius(center: LatLng, max_radius: Length) -> Self {
        Self {
            center,
            min_radius: Length::new::<meter>(0.0),
            max_radius,
        }
    }

    /// Creates a `LocalitiesInput` starting from a ring area around a central location.
    ///
    /// # Arguments
    ///
    /// * `center` - Location at the center of the search area.
    /// * `distance` - Distance of the search area from the center. This defines the median circle of the ring area.
    /// * `thickness` - Thickness of the search area. This defines the inner and outer borders of the ring area.
    pub fn from_distance(center: LatLng, distance: Length, thickness: Length) -> Self {
        let min_radius = distance - thickness;
        let max_radius = distance + thickness;
        Self {
            center,
            min_radius,
            max_radius,
        }
    }
}