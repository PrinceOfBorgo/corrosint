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

// Whether `a` and `b` differ by at most `tolerance`.
fn close_to(a, b, tolerance) {
    (a - b).abs() <= tolerance
}

fn test() {
    // Distances: a degree of latitude is about 111.2 km, a degree of
    // longitude shrinks with the cosine of the latitude.
    let point = #{ lat: 45.0, lng: 10.0 };
    assert_eq(distance_km(point, point), 0.0);
    let north = #{ lat: 46.0, lng: 10.0 };
    assert(close_to(distance_km(point, north), 111.195, 0.01));
    assert(close_to(distance_km(north, point), distance_km(point, north), 1e-9), "symmetric");
    let equator = #{ lat: 0.0, lng: 0.0 };
    assert(close_to(distance_km(equator, #{ lat: 0.0, lng: 1.0 }), 111.195, 0.01));
    assert(close_to(distance_km(point, #{ lat: 45.0, lng: 11.0 }), 78.63, 0.05));

    // Places as returned by the API.
    let places = parse_json(read_file("google/fixtures/places_nearby.json")).places;
    let town = to_locality(places[0]);
    assert_eq(town.name, "Paese di Prova");
    assert_eq(town.place_id, "test-place-1");
    assert_eq(town.position, #{ lat: 45.05, lng: 10.05 });
    // 0.1° of latitude (11.13 km) by 0.1° of longitude at 45° (7.87 km).
    assert(close_to(town.size, 87.62, 0.05), `size ${town.size}`);
    let hamlet = to_locality(places[1]);
    assert_eq(hamlet.name, "Frazione di Prova");
    assert_eq(hamlet.position, ());
    assert_eq(hamlet.size, 0.0);

    // The circles covering the part of a search beyond its farthest result
    // cover all of it.
    let circle = #{ lat: 45.0, lng: 10.0, radius: 10.0 };
    let children = uncovered(circle, 4.0, circle, 0.0, 10.0);
    assert(!children.is_empty());
    for child in children {
        assert_eq(child.radius, 4.0);
        let offset = distance_km(circle, child);
        assert(offset + child.radius > 4.0 && offset - child.radius < 10.0, "each circle reaches the uncovered part");
    }
    let km_per_lng = 111.32 * (45.0 * PI() / 180.0).cos();
    for distance in [4.5, 7.0, 9.9] {
        for step in 0..24 {
            let angle = step.to_float() * PI() / 12.0;
            let target = #{ lat: 45.0 + distance * angle.sin() / 111.32, lng: 10.0 + distance * angle.cos() / km_per_lng };
            assert(
                children.some(|child| distance_km(target, child) <= child.radius * 1.01),
                `${target} (${distance} km from the center) is not covered`
            );
        }
    }

    // Circle sizes stay between 1/8 and 1/2 of the parent.
    assert(uncovered(circle, 0.0, circle, 0.0, 10.0).all(|child| child.radius == 1.25));
    assert(uncovered(circle, 9.0, circle, 0.0, 10.0).all(|child| child.radius == 5.0));
    // Circles inside the minimum radius are not searched.
    let all = uncovered(circle, 1.0, circle, 0.0, 10.0);
    let ring = uncovered(circle, 1.0, circle, 8.0, 10.0);
    assert(!ring.is_empty());
    assert(ring.all(|child| distance_km(circle, child) + child.radius > 8.0));
    assert(ring.len() < all.len(), "the circles inside 8 km are dropped");

    // The next circle is the largest one, then the farthest from those
    // already searched.
    let small = #{ lat: 45.0, lng: 10.0, radius: 1.0 };
    let large = #{ lat: 45.0, lng: 10.1, radius: 2.0 };
    assert_eq(next_circle([small, large], []), 1);
    let near = #{ lat: 45.0, lng: 10.01, radius: 1.0 };
    let far = #{ lat: 45.5, lng: 10.0, radius: 1.0 };
    let searched = [#{ lat: 45.0, lng: 10.0, radius: 5.0 }];
    assert_eq(next_circle([near, far], searched), 1);
    assert_eq(next_circle([far, near], searched), 0);
}