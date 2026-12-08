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

// URL building and display of the results.
fn test() {
    assert_eq(search_url("esempio", "Paese di Prova (XX)"), "/ricerca/esempio/Paese%20di%20Prova%20%28XX%29");
    assert_eq(search_url(" pizzeria ", " "), "/ricerca/pizzeria");
    let failed = false;
    try { search_url("", "Roma"); } catch { failed = true; }
    assert(failed, "an empty search is refused");

    // The site serves its next page URLs with raw spaces.
    assert_eq(
        url_join("https://www.paginegialle.it", "/ricerca/esempio/Paese di Prova (XX)/p-2"),
        "https://www.paginegialle.it/ricerca/esempio/Paese%20di%20Prova%20(XX)/p-2"
    );

    let display = types()[0].display;
    let business = #{ name: "Pizzeria Esempio", category: "Pizzerie", address: "Via di Prova, 1", phones: ["000 0000004"] };
    assert_eq(display.call(business), "Pizzeria Esempio\n\tPizzerie\n\tVia di Prova, 1\n\t000 0000004");
}