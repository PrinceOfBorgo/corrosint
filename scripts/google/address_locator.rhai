// Geocodes addresses with the Google Maps Geocoding API.

import "google/google" as google;

fn types() {
    [
        #{
            name: "Located address",
            display: |r| `${r.info}` + "\n\t" + `(${r.position.lat}, ${r.position.lng})`,
            position: |r| r.position,
        },
    ]
}

fn node() {
    #{
        kind: "address_locator",
        title: "Address locator",
        category: "Google",
        description: "Geocodes every address with Google Maps. Requires Geocoding API enabled for the key.",
        inputs: ["client: Google Maps client", "addresses: [impl Address]"],
        outputs: ["locations: [Located address]"],
    }
}

fn run(client, addresses) {
    let locations = [];
    for info in addresses {
        let response = google::get(client, "geocode", `address=${url_encode(info.address())}`);
        let position = first_position(response);
        if position != () {
            locations.push(#{ info: info, position: position });
        }
    }
    locations
}

// The position of the first result of a geocoding response, `()` if none.
fn first_position(response) {
    if response.results.is_empty() {
        return ();
    }
    let location = response.results[0].geometry.location;
    #{ lat: location.lat, lng: location.lng }
}

fn test() {
    let found = parse_json(read_file("google/fixtures/geocode.json"));
    assert_eq(first_position(found), #{ lat: 45.125, lng: 10.25 }, "the first, most relevant result");
    let none = parse_json(`{ "results": [], "status": "ZERO_RESULTS" }`);
    assert_eq(first_position(none), ());

    let display = types()[0].display;
    let location = #{ info: "VIA DI PROVA, 1", position: #{ lat: 45.125, lng: 10.25 } };
    assert_eq(display.call(location), "VIA DI PROVA, 1\n\t(45.125, 10.25)");
}
