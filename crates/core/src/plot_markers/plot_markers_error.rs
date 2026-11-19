use derive_more::{Display, Error, From};

#[derive(Debug, Display, Error, From)]
pub enum PlotMarkersError {
    Io(std::io::Error),
    GoogleMaps(google_maps::Error),
    Json(serde_json::Error),
    #[display("no positions to plot")]
    #[from(skip)]
    NoPositions,
}