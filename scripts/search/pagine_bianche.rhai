// Search on paginebianche.it: people or businesses by name and location, or
// whoever has a phone number or an address.
//
// If the site changes its HTML, update the CSS selectors in `search/pagine.rhai`.

import "search/pagine" as pagine;

fn types() {
    [
        #{
            name: "Pagine Bianche result",
            // `category` is empty for people.
            display: |r| {
                let text = r.name;
                if (r.category ?? "") != "" {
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
        kind: "pagine_bianche",
        title: "Pagine Bianche",
        category: "Search",
        description: "Searches paginebianche.it, following the result pages (25 results each, 200 at most).\n\
        \n\
        `mode` sets what `query` is:\n\
        - the name of people, searched in `location`;\n\
        - the name of businesses and public bodies, searched in `location`;\n\
        - a phone number;\n\
        - an address.\n\
        \n\
        `location` is only used by name searches.",
        inputs: ["query: Text", "location: Option<Text>"],
        outputs: ["results: [Pagine Bianche result]"],
        params: [
            #{ name: "mode", value: "people", choices: ["people", "businesses", "phone", "address"] },
            #{ name: "max_results", value: 200 },
        ],
    }
}

fn run(query, location) {
    let url = search_url(param("mode"), query, location ?? "");
    let results = pagine::search("https://www.paginebianche.it", url, param("max_results"));
    report(`${results.len()} results`);
    results
}

// The URL of the first result page.
fn search_url(mode, query, location) {
    query.trim();
    location.trim();
    if query == "" {
        throw "nothing to search: `query` is empty";
    }
    let query = url_encode(query);
    let location = url_encode(location);
    switch mode {
        "people" => `/persone?qs=${query}&dv=${location}`,
        "businesses" => `/aziende?qs=${query}&dv=${location}`,
        "phone" => `/cerca-da-numero?qs=${query}`,
        "address" => `/cerca-da-indirizzo?dv=${query}`,
        _ => { throw "unknown mode `" + mode + "`"; }
    }
}

// URL building and display of the results.
fn test() {
    assert_eq(
        search_url("people", "esempio", "Paese di Prova (XX)"),
        "/persone?qs=esempio&dv=Paese%20di%20Prova%20%28XX%29"
    );
    assert_eq(search_url("businesses", "esempio", ""), "/aziende?qs=esempio&dv=");
    // The location only applies to name searches.
    assert_eq(search_url("phone", " 000 0000003 ", "Roma"), "/cerca-da-numero?qs=000%200000003");
    assert_eq(
        search_url("address", "Via Inventata, 2", "Roma"),
        "/cerca-da-indirizzo?dv=Via%20Inventata%2C%202"
    );
    let failed = false;
    try { search_url("phone", " ", ""); } catch { failed = true; }
    assert(failed, "an empty query is refused");

    let display = types()[0].display;
    let person = #{ name: "ESEMPIO MARIO", address: "VIA DI PROVA, 1", phones: ["000 0000001", "000 0000002"] };
    assert_eq(display.call(person), "ESEMPIO MARIO\n\tVIA DI PROVA, 1\n\t000 0000001, 000 0000002");
    let business = #{ name: "Farmacia Esempio", category: "Farmacie", address: "Via Inventata, 2", phones: [] };
    assert_eq(display.call(business), "Farmacia Esempio\n\tFarmacie\n\tVia Inventata, 2");
}