use derive_more::{Display, Error, From};

#[derive(Debug, Display, Error, From)]
pub enum AddressLocatorError {
    Reqwest(reqwest::Error),
    GoogleMaps(google_maps::Error),
}
