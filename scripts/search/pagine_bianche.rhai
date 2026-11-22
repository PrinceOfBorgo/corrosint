// People search on paginebianche.it.
//
// If the site changes its HTML, update the CSS selectors in `parse_page`.

const SITE = "https://www.paginebianche.it";
// Safety net: the site stops at 8 pages of 25 results.
const MAX_PAGES = 20;
// Pause between page requests (ms), to be gentle with the site.
const PAGE_DELAY = 300;

fn types() {
    [
        #{
            name: "Pagine Bianche result",
            display: |r| {
                let text = r.name + "\n\t" + r.address;
                if !r.phones.is_empty() {
                    text += "\n\t" + r.phones.join(", ");
                }
                text
            },
            address: |r| r.address,
        },
    ]
}

fn node() {
    #{
        kind: "pagine_bianche",
        title: "Pagine Bianche",
        category: "Search",
        description: "Searches people by name and location on paginebianche.it, following the result pages (25 results each, 200 at most).",
        inputs: ["name: Text", "location: Text"],
        outputs: ["results: [Pagine Bianche result]"],
        params: [#{ name: "max_results", value: 200 }],
    }
}

fn run(name, location) {
    let max_results = param("max_results");
    if max_results < 0 {
        max_results = 0;
    }
    let url = `${global::SITE}/persone?qs=${url_encode(name)}&dv=${url_encode(location)}`;
    let results = [];

    for page in 0..global::MAX_PAGES {
        if url == () || results.len() >= max_results {
            break;
        }
        if page > 0 {
            sleep(global::PAGE_DELAY);
        }
        let parsed = parse_page(http_get(url));
        if parsed.items.is_empty() {
            break;
        }
        results += parsed.items;
        url = if parsed.next == () { () } else { url_join(global::SITE, parsed.next) };
    }

    results.truncate(max_results);
    report(`${results.len()} results`);
    results
}

// The results of a page, and the URL of the next page (`()` on the last one).
fn parse_page(html) {
    let page = parse_html(html);
    let items = [];
    for item in page.select("div.search-itm") {
        let result = #{
            name: item.text(".search-itm__rag"),
            address: item.text(".search-itm__adr"),
            phones: item.texts(".search-itm__phone-item"),
            url: item.attr(".search-itm__info a[href]", "href"),
        };
        if result.name != "" {
            items.push(result);
        }
    }

    let next = page.attr("a.next-page-btn[data-pageurl]", "data-pageurl");
    if next != () {
        next.trim();
        if next == "" {
            next = ();
        }
    }
    #{ items: items, next: next }
}
