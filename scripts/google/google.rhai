// Helpers shared by the Google Maps scripts (a library: it declares no node).

// Calls a Google Maps web service (e.g. `geocode`) and returns its JSON
// response. `query` is the URL query, without the API key.
fn get(client, service, query) {
    let url = `https://maps.googleapis.com/maps/api/${service}/json?${query}&key=${url_encode(client.api_key)}`;
    let response = parse_json(http_get(url));
    if response.status != "OK" && response.status != "ZERO_RESULTS" {
        throw `Google Maps ${service}: ${response.status} ${response.error_message ?? ""}`;
    }
    response
}
