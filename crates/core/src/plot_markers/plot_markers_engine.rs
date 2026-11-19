use {
    super::{PlotMarkersError, map_server},
    crate::{SearchEngine, TryToLatLng},
    google_maps::LatLng,
    serde::Serialize,
    std::{fmt::Display, marker::PhantomData},
};

/// Shows positions in the browser on a local OpenStreetMap-based page, one marker
/// per position. Each marker links to the same point on Google Maps.
pub struct PlotMarkersEngine<Input: TryToLatLng> {
    _phantom: PhantomData<Input>,
}

impl<Input: TryToLatLng> PlotMarkersEngine<Input> {
    pub fn new() -> Self {
        Self {
            _phantom: PhantomData,
        }
    }
}

impl<Input: TryToLatLng> Default for PlotMarkersEngine<Input> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Input: TryToLatLng + Display + Send + Sync> SearchEngine for PlotMarkersEngine<Input> {
    type Input = Vec<Input>;
    type Output = Result<(), PlotMarkersError>;

    async fn search(&mut self, input: &Self::Input) -> Self::Output {
        let markers: Vec<Marker> = input
            .iter()
            .filter_map(|item| {
                Some(Marker {
                    position: *item.try_to_latlng()?,
                    label: item.to_string(),
                })
            })
            .collect();

        if markers.is_empty() {
            return Err(PlotMarkersError::NoPositions);
        }
        let url = map_server::serve(map_html(&markers)?)?;
        Ok(webbrowser::open(&url)?)
    }
}

#[derive(Debug, Serialize)]
struct Marker {
    position: LatLng,
    label: String,
}

fn map_html(markers: &[Marker]) -> Result<String, serde_json::Error> {
    // `<` is escaped so that labels cannot close the <script> element.
    let json = serde_json::to_string(markers)?.replace('<', "\\u003c");
    Ok(MAP_TEMPLATE.replace("__MARKERS__", &json))
}

const MAP_TEMPLATE: &str = r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>OSINT markers</title>
<link rel="stylesheet" href="https://unpkg.com/leaflet@1.9.4/dist/leaflet.css"
  integrity="sha256-p4NxAoJBhIIN+hmNHrzRCf9tD/miZyoHS5obTRR9BMY=" crossorigin="">
<script src="https://unpkg.com/leaflet@1.9.4/dist/leaflet.js"
  integrity="sha256-20nQCchB9co0qIjJZRGuk2/Z9VM+kNiyxNV1lvTlZBo=" crossorigin=""></script>
<style>
  html, body, #map { height: 100%; margin: 0; }
  .label { white-space: pre-line; margin-bottom: 4px; }
</style>
</head>
<body>
<div id="map"></div>
<script>
const markers = __MARKERS__;
const map = L.map("map");
L.tileLayer("https://tile.openstreetmap.org/{z}/{x}/{y}.png", {
  maxZoom: 19,
  attribution: '&copy; <a href="https://www.openstreetmap.org/copyright">OpenStreetMap</a> contributors',
}).addTo(map);

const bounds = [];
for (const { position, label } of markers) {
  const point = [position.lat, position.lng];
  bounds.push(point);

  // Labels come from scraped pages: only ever inserted as text.
  const popup = document.createElement("div");
  const text = document.createElement("div");
  text.className = "label";
  text.textContent = label;
  const link = document.createElement("a");
  link.href = "https://www.google.com/maps/search/?api=1&query=" + encodeURIComponent(point.join(","));
  link.target = "_blank";
  link.rel = "noopener";
  link.textContent = "Open in Google Maps";
  popup.append(text, link);

  const tooltip = document.createElement("span");
  tooltip.textContent = label.split("\n")[0];

  L.marker(point).bindTooltip(tooltip).bindPopup(popup).addTo(map);
}
map.fitBounds(bounds, { padding: [40, 40], maxZoom: 16 });
</script>
</body>
</html>
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(lat: f64, lng: f64, label: &str) -> Marker {
        Marker {
            position: LatLng::try_from_f64(lat, lng).unwrap(),
            label: label.to_owned(),
        }
    }

    #[test]
    fn map_page_contains_every_marker_with_escaped_labels() {
        let html = map_html(&[
            marker(43.5718, 12.1408, "ROSSI MARIO\n\tVIA ROMA, 1"),
            marker(43.6, 12.2, "</script><script>alert(1)</script>"),
        ])
        .unwrap();

        assert!(html.contains(r#""lat":43.5718,"lng":12.1408"#));
        assert!(html.contains(r#""label":"ROSSI MARIO\n\tVIA ROMA, 1""#));
        assert!(!html.contains("<script>alert"));
        assert!(html.contains(r"\u003c/script>\u003cscript>alert(1)"));
        assert!(!html.contains("__MARKERS__"));
    }
}
