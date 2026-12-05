// Business search on paginegialle.it.
//
// If the site changes its HTML, update the CSS selectors in `search/pagine.rhai`.

import "search/pagine" as pagine;

fn types() {
    [
        #{
            name: "Pagine Gialle result",
            display: |r| {
                let text = r.name;
                if r.category != "" {
                    text += "\n\t" + r.category;
                }
                text += "\n\t" + r.address;
                if !r.phones.is_empty() {
                    text += "\n\t" + r.phones.join(", ");
                }
                text
            },
            address: |r| r.address,
            phones: |r| r.phones,
        },
    ]
}

fn node() {
    #{
        kind: "pagine_gialle",
        title: "Pagine Gialle",
        category: "Search",
        description: "Searches businesses by name or activity (e.g. `pizzeria`) and location on paginegialle.it, following the result pages (25 results each).\n\
        \n\
        An empty `location` searches all of Italy.",
        inputs: ["what: Text", "location: Option<Text>"],
        outputs: ["results: [Pagine Gialle result]"],
        params: [#{ name: "max_results", value: 200 }],
    }
}

fn run(what, location) {
    let url = search_url(what, location ?? "");
    let results = pagine::search("https://www.paginegialle.it", url, param("max_results"));
    report(`${results.len()} results`);
    results
}

// `/ricerca/<what>/<location>`, or `/ricerca/<what>` without a location.
fn search_url(what, location) {
    what.trim();
    location.trim();
    if what == "" {
        throw "nothing to search: `what` is empty";
    }
    let url = `/ricerca/${url_encode(what)}`;
    if location != "" {
        url += `/${url_encode(location)}`;
    }
    url
}
