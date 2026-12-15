// Helpers shared by the Google Maps scripts (a library: it declares no node).

// Calls a Google Maps web service (e.g. `geocode`) and returns its JSON
// response. `query` is the URL query, without the API key.
fn get(client, service, query) {
    let url = `https://maps.googleapis.com/maps/api/${service}/json?${query}&key=${url_encode(client.api_key)}`;
    check(service, parse_json(http_get(url)))
}

// The response of a Google Maps web service, failing if its status is an
// error.
fn check(service, response) {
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
        throw places_error(`${error}`);
    }
}

// The message of a failed Places API (New) call, with a hint on access errors.
fn places_error(message) {
    if message.contains("403 Forbidden") {
        message += access_hint("Places API (New)");
    }
    message
}

fn test() {
    let found = #{ status: "OK", results: [1] };
    assert_eq(check("geocode", found), found);
    let none = #{ status: "ZERO_RESULTS", results: [] };
    assert_eq(check("geocode", none), none);

    let message = "";
    try {
        check("geocode", #{ status: "REQUEST_DENIED", error_message: "The provided API key is invalid." });
    } catch (error) {
        message = error;
    }
    assert(message.starts_with("Google Maps geocode: REQUEST_DENIED The provided API key is invalid."), message);
    assert(message.contains("Google Cloud Console"), "access errors explain what to check");

    message = "";
    try { check("geocode", #{ status: "OVER_QUERY_LIMIT" }); } catch (error) { message = error; }
    assert(message.contains("OVER_QUERY_LIMIT"), message);
    assert(!message.contains("Google Cloud Console"), "only access errors have the hint");

    let denied = places_error("POST https://places.googleapis.com/v1/places:searchNearby: 403 Forbidden: {}");
    assert(denied.contains("Places API (New) is enabled"), denied);
    assert_eq(places_error("POST ...: 400 Bad Request"), "POST ...: 400 Bad Request");
}
