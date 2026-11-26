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
        if !response.results.is_empty() {
            let location = response.results[0].geometry.location;
            locations.push(#{ info: info, position: #{ lat: location.lat, lng: location.lng } });
        }
    }
    locations
}
