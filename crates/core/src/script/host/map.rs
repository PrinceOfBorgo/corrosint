//! `show_map`: markers on a local OpenStreetMap page, each linking to Google Maps.

use {
    super::map_server,
    crate::{
        LatLng,
        script::{ScriptResult, item::Item, record},
    },
    rhai::{Array, Dynamic, Engine, Map},
    serde::Serialize,
};

pub(super) fn register(engine: &mut Engine) {
    engine.register_fn("show_map", show_map);
}

/// Opens a map with a marker per entry of `markers`: items with a position
/// (skipped if they have no coordinates) or `#{ lat, lng, label }` maps.
/// Returns the number of markers.
fn show_map(markers: Array) -> ScriptResult<i64> {
    let mut parsed = Vec::new();
    for marker in markers {
        if let Some(marker) = parse_marker(marker)? {
            parsed.push(marker);
        }
    }
    if parsed.is_empty() {
        return Err("no positions to plot".into());
    }
    let html = map_html(&parsed).map_err(|error| error.to_string())?;
    let url = map_server::serve(html).map_err(|error| format!("cannot serve the map: {error}"))?;
    webbrowser::open(&url).map_err(|error| format!("cannot open the browser: {error}"))?;
    Ok(parsed.len() as i64)
}

fn parse_marker(marker: Dynamic) -> ScriptResult<Option<Marker>> {
    if let Some(item) = marker.clone().try_cast::<Item>() {
        let position = item
            .0
            .view::<dyn crate::TryToLatLng>()
            .ok_or_else(|| format!("`{}` has no position", item.0.type_info().name()))?;
        return Ok(position.try_to_latlng().map(|&position| Marker {
            position,
            label: position_label(&item),
        }));
    }

    let ty = marker.type_name();
    let mut map = marker
        .try_cast::<Map>()
        .ok_or_else(|| format!("markers must be items or `#{{ lat, lng, label }}`, not `{ty}`"))?;
    let label = map
        .remove("label")
        .map(|label| label.to_string())
        .unwrap_or_default();
    let position = record::position(map.into())
        .map_err(|error| format!("{error:#}"))?
        .ok_or("markers need a position")?;
    Ok(Some(Marker { position, label }))
}

fn position_label(item: &Item) -> String {
    item.0
        .display()
        .unwrap_or_else(|| item.0.type_info().name().to_owned())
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
<title>Corrosint markers</title>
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
            position: LatLng::new(lat, lng).unwrap(),
            label: label.to_owned(),
        }
    }

    #[test]
    fn map_page_contains_every_marker_with_escaped_labels() {
        let html = map_html(&[
            marker(45.125, 10.25, "ESEMPIO MARIO\n\tVIA DI PROVA, 1"),
            marker(43.6, 12.2, "</script><script>alert(1)</script>"),
        ])
        .unwrap();

        assert!(html.contains(r#""lat":45.125,"lng":10.25"#));
        assert!(html.contains(r#""label":"ESEMPIO MARIO\n\tVIA DI PROVA, 1""#));
        assert!(!html.contains("<script>alert"));
        assert!(html.contains(r"\u003c/script>\u003cscript>alert(1)"));
        assert!(!html.contains("__MARKERS__"));
    }
}
