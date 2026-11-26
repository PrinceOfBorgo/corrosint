// The most important localities around a position, with the Google Places API
// (New) Nearby Search.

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
        description: "The `max_results` most important (largest) localities between the minimum and maximum radius around the center, villages and hamlets included. Searches the whole area with up to `max_requests` billed requests. Requires Places API (New) enabled for the key.",
        inputs: ["client: Google Maps client", "center: impl Position"],
        outputs: ["localities: [Locality]"],
        params: [
            #{ name: "min_radius_km", value: 0.0 },
            #{ name: "max_radius_km", value: 10.0 },
            #{ name: "max_results", value: 20 },
            #{ name: "max_requests", value: 30 },
        ],
    }
}

// A Nearby Search returns at most 20 places, the nearest ones: a dense area
// (e.g. many hamlets) hides the localities farther away. When a search is
// full, the part of its circle beyond the farthest result is covered with
// smaller circles, searched in turn (largest first, spread over the area, so
// that a limited number of requests still samples all of it). The localities
// found are then ranked by the size of their viewport.
fn run(client, center) {
    let origin = center.position();
    if origin == () {
        throw "the center has no coordinates";
    }
    let min_radius = param("min_radius_km");
    let max_radius = param("max_radius_km");
    let max_results = param("max_results");
    let max_requests = param("max_requests");
    if max_radius <= 0.0 || max_radius > 50.0 {
        throw "max_radius_km must be greater than 0 and at most 50 (Google's limit)";
    }
    if max_results < 1 || max_requests < 1 {
        throw "max_results and max_requests must be at least 1";
    }

    let pending = [#{ lat: origin.lat, lng: origin.lng, radius: max_radius }];
    let searched = [];
    let found = #{};
    let requests = 0;
    while pending.len() > 0 && requests < max_requests {
        let circle = pending.remove(next_circle(pending, searched));
        searched.push(circle);
        let places = nearby(client, circle);
        requests += 1;

        let farthest = 0.0;
        for place in places {
            let locality = to_locality(place);
            if locality.position != () {
                farthest = max(farthest, distance_km(circle, locality.position));
            }
            found[place.id] = locality;
        }
        if places.len() == page_size() {
            pending += uncovered(circle, farthest, origin, min_radius, max_radius);
        }
    }
    if pending.len() > 0 {
        report(`area not fully searched after ${requests} requests: raise max_requests for more accurate results`);
    }

    let localities = found.values().filter(|locality| {
        if locality.position == () {
            return min_radius <= 0.0;
        }
        let distance = distance_km(origin, locality.position);
        distance >= min_radius && distance <= max_radius
    });
    localities.sort(|a, b| if a.size > b.size { -1 } else if a.size < b.size { 1 } else { 0 });
    localities.truncate(max_results);
    localities.map(|locality| #{
        name: locality.name,
        place_id: locality.place_id,
        position: locality.position,
    })
}

// Maximum number of places returned by a Nearby Search.
fn page_size() {
    20
}

// Index of the circle to search next: the largest one, and among those the
// farthest from the circles already searched.
fn next_circle(pending, searched) {
    let best = 0;
    let best_gap = -1.0;
    for (circle, i) in pending {
        let gap = 1e9;
        for done in searched {
            gap = min(gap, distance_km(circle, done));
        }
        let larger = circle.radius > pending[best].radius * 1.001;
        let same_size = circle.radius > pending[best].radius * 0.999;
        if larger || (same_size && gap > best_gap) {
            best = i;
            best_gap = gap;
        }
    }
    best
}

// Circles covering the part of `circle` farther than `covered_km` from its
// center (a hexagonal grid), which intersect the searched ring.
fn uncovered(circle, covered_km, origin, min_radius, max_radius) {
    let radius = min(max(covered_km, circle.radius / 8.0), circle.radius / 2.0);
    let step = radius * 3.0.sqrt();
    let n = ((circle.radius + radius) / step).floor().to_int() + 1;
    let circles = [];
    for j in -n..=n {
        for i in -n..=n {
            let x = step * (i.to_float() + 0.5 * (j % 2).abs().to_float());
            let y = step * j.to_float() * 3.0.sqrt() / 2.0;
            let offset = (x * x + y * y).sqrt();
            if offset + radius <= covered_km || offset - radius >= circle.radius {
                continue;
            }
            let lat = circle.lat + y / 111.32;
            let lng = circle.lng + x / (111.32 * (circle.lat * PI() / 180.0).cos());
            let child = #{ lat: lat, lng: lng, radius: radius };
            let from_origin = distance_km(origin, child);
            if from_origin + radius <= min_radius || from_origin - radius >= max_radius {
                continue;
            }
            circles.push(child);
        }
    }
    circles
}

// The localities within the circle, nearest first.
fn nearby(client, circle) {
    let request = #{
        includedTypes: ["locality"],
        maxResultCount: page_size(),
        rankPreference: "DISTANCE",
        locationRestriction: #{
            circle: #{
                center: #{ latitude: circle.lat, longitude: circle.lng },
                radius: circle.radius * 1000.0,
            },
        },
    };
    let fields = "places.id,places.displayName,places.location,places.viewport";
    google::places(client, "places:searchNearby", request, fields).places ?? []
}

// A place as a locality, with `size`: the area of its viewport (km²).
fn to_locality(place) {
    let position = if place.location == () {
        ()
    } else {
        #{ lat: place.location.latitude, lng: place.location.longitude }
    };
    let size = 0.0;
    let low = place.viewport?.low;
    let high = place.viewport?.high;
    if low != () && high != () {
        let width = (high.longitude - low.longitude) * 111.32 * (low.latitude * PI() / 180.0).cos();
        size = (high.latitude - low.latitude) * 111.32 * width.abs();
    }
    #{ name: place.displayName?.text, place_id: place.id, position: position, size: size }
}

// Great-circle distance between two `#{ lat, lng }`, in kilometers.
fn distance_km(a, b) {
    let to_rad = PI() / 180.0;
    let d_lat = (b.lat - a.lat) * to_rad;
    let d_lng = (b.lng - a.lng) * to_rad;
    let h = (d_lat / 2.0).sin() ** 2 + (a.lat * to_rad).cos() * (b.lat * to_rad).cos() * (d_lng / 2.0).sin() ** 2;
    2.0 * 6371.0 * h.sqrt().asin()
}