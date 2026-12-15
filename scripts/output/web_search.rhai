// Searches every item on the web.

fn node() {
    #{
        kind: "web_search",
        title: "Web search",
        category: "Output",
        description: "Opens a browser search for every item (`{}` in the URL is replaced by the item).",
        inputs: ["queries: [impl Display]"],
        params: [
            #{ name: "url", value: "https://www.google.com/search?q={}" },
            #{ name: "max_tabs", value: 5 },
        ],
    }
}

fn run(queries) {
    let template = param("url");
    let max_tabs = param("max_tabs");
    let opened = 0;
    for query in queries {
        if opened >= max_tabs {
            break;
        }
        let url = search_url(template, `${query}`);
        open_url(url);
        report(url);
        opened += 1;
    }
}

// `template` with every `{}` replaced by `query`, encoded for a URL.
fn search_url(template, query) {
    template.replace("{}", url_encode(query));
    template
}

fn test() {
    let google = "https://www.google.com/search?q={}";
    assert_eq(search_url(google, "esempio mario"), "https://www.google.com/search?q=esempio%20mario");
    assert_eq(
        search_url(google, "a&b=c#d/è"),
        "https://www.google.com/search?q=a%26b%3Dc%23d%2F%C3%A8",
        "characters with a meaning in URLs are encoded"
    );
    assert_eq(search_url("https://example.com/{}?q={}", "x y"), "https://example.com/x%20y?q=x%20y");
    assert_eq(search_url("https://example.com/", "x"), "https://example.com/", "no placeholder");

    // The template is not changed.
    let template = google;
    search_url(template, "x");
    assert_eq(template, google);
}
