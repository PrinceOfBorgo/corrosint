// Cities around a position, with the Google Places API (Nearby Search).

import "google/google" as google;

fn types() {
    [
        #{
            name: "Locality",
            display: |r| r.name ?? "N/A",
            position: |r| r.position,
        },
    ]
}

fn node() {
    #{
        kind: "localities",
        title: "Localities",
        category: "Google",
        description: "Cities between the minimum and maximum radius around the center.",
        inputs: ["client: Google Maps client", "center: impl Position"],
        outputs: ["localities: [Locality]"],
        params: [
            #{ name: "min_radius_km", value: 0.0 },
            #{ name: "max_radius_km", value: 10.0 },
        ],
    }
}

fn run(client, center) {
    let position = center.position();
    if position == () {
        throw "the center has no coordinates";
    }

    let places = nearby(client, position, param("max_radius_km"));
    let min_radius = param("min_radius_km");
    if min_radius > 0.0 {
        let inner = nearby(client, position, min_radius).map(|place| place.place_id);
        places = places.filter(|place| !inner.contains(place.place_id));
    }

    places.map(|place| {
        let location = place.geometry?.location;
        #{
            name: place.name,
            place_id: place.place_id,
            position: if location == () { () } else { #{ lat: location.lat, lng: location.lng } },
        }
    })
}

// Places of type `cities` within `radius_km` of `position` (the first page of
// results, as returned by Google).
fn nearby(client, position, radius_km) {
    let radius = (radius_km * 1000.0).to_int();
    if radius < 0 {
        radius = 0;
    }
    let query = `location=${position.lat},${position.lng}&radius=${radius}&type=cities`;
    google::get(client, "place/nearbysearch", query).results
}
