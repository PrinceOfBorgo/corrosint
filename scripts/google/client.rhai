// A Google Maps client: the API key used by the other Google nodes.

fn types() {
    [
        // Not displayable, so that the key is never shown or logged.
        #{ name: "Google Maps client" },
    ]
}

fn node() {
    #{
        kind: "google_client",
        title: "Google client",
        category: "Google",
        description: "Google Maps client. An empty API key falls back to GOOGLE_API_KEY (environment or .env). Each Google node needs its own API enabled for the key (see the node's description).",
        outputs: ["client: Google Maps client"],
        params: [#{ name: "api_key", value: "", secret: true }],
    }
}

fn run() {
    let key = param("api_key");
    key.trim();
    if key == "" {
        key = env("GOOGLE_API_KEY") ?? "";
    }
    if key == "" {
        throw "no API key: set `api_key` or GOOGLE_API_KEY";
    }
    #{ api_key: key }
}
