// Helpers shared by the Google Maps scripts (a library: it declares no node).

// Calls a Google Maps web service (e.g. `geocode`) and returns its JSON
// response. `query` is the URL query, without the API key.
fn get(client, service, query) {
    let url = `https://maps.googleapis.com/maps/api/${service}/json?${query}&key=${url_encode(client.api_key)}`;
    let response = parse_json(http_get(url));
    if response.status != "OK" && response.status != "ZERO_RESULTS" {
        let hint = if response.status == "REQUEST_DENIED" { access_hint("the API") } else { "" };
        throw `Google Maps ${service}: ${response.status} ${response.error_message ?? ""}${hint}`;
    }
    response
}

// Appended to access errors: each Google API must be enabled for the key.
fn access_hint(api) {
    ` (check the key, and that ${api} is enabled for it in the Google Cloud Console)`
}

// Calls a method of the Places API (New), e.g. `places:searchNearby`, with the
// `request` map as JSON body, and returns its JSON response. `fields` is the
// field mask (the fields of the response to return).
fn places(client, method, request, fields) {
    let headers = #{
        "Content-Type": "application/json",
        "X-Goog-Api-Key": client.api_key,
        "X-Goog-FieldMask": fields,
    };
    let url = `https://places.googleapis.com/v1/${method}`;
    try {
        parse_json(http_post(url, request.to_json(), headers))
    } catch (error) {
        let message = `${error}`;
        if message.contains("403 Forbidden") {
            message += access_hint("Places API (New)");
        }
        throw message;
    }
}
