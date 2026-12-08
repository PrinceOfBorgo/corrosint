// Helpers shared by the Pagine Bianche and Pagine Gialle scripts (a library:
// it declares no node). Both sites list their results with the same HTML: if
// it changes, update the CSS selectors in `parse_page`.

// Safety net on the pages followed by each search (the sites stop at 8 pages
// of 25 results).
fn max_pages() {
    20
}

// Pause between requests (ms), to be gentle with the sites.
fn page_delay() {
    300
}

// The results of the search starting at `url` (relative to `site`), following
// its result pages, `max_results` at most.
fn search(site, url, max_results) {
    if max_results < 0 {
        max_results = 0;
    }
    let results = [];
    for page in 0..max_pages() {
        if url == () || results.len() >= max_results {
            break;
        }
        if page > 0 {
            sleep(page_delay());
        }
        let parsed = parse_page(http_get(url_join(site, url)));
        if parsed.items.is_empty() {
            break;
        }
        results += parsed.items;
        url = parsed.next;
    }
    results.truncate(max_results);
    results
}

// The results of a page, and the URL of the next page (`()` on the last one).
// `category` is empty for people.
fn parse_page(html) {
    let page = parse_html(html);
    let items = [];
    for item in page.select("div.search-itm") {
        let result = #{
            name: item.text(".search-itm__rag"),
            category: item.text(".search-itm__category"),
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


// Parsing of the saved pages in `search/fixtures`.
fn test() {
    let page = parse_page(read_file("search/fixtures/pagine_results.html"));
    assert_eq(page.items.len(), 3);
    assert_eq(page.next, (), "last page");

    let person = page.items[0];
    assert_eq(person.name, "ESEMPIO MARIO");
    assert_eq(person.category, "");
    assert_eq(person.address, "VIA DI PROVA, 1 - 00000 PAESE DI PROVA (XX)");
    assert_eq(person.phones, ["000 0000001", "000 0000002"]);
    assert_eq(person.url, "https://www.paginebianche.it/scheda/paese-di-prova/esempio-mario.abc");

    let without_details = page.items[1];
    assert_eq(without_details.name, "PROVA ANNA");
    assert_eq(without_details.address, "");
    assert_eq(without_details.phones, []);
    assert_eq(without_details.url, ());

    let business = page.items[2];
    assert_eq(business.name, "Farmacia Esempio");
    assert_eq(business.category, "Farmacie");
    assert_eq(business.phones, ["000 0000003"]);

    let page = parse_page(read_file("search/fixtures/pagine_next_page.html"));
    assert_eq(page.items.len(), 1);
    assert_eq(
        url_join("https://www.paginebianche.it", page.next),
        "https://www.paginebianche.it/persone?qs=esempio&dv=prova&p=2"
    );

    let empty = parse_page("<html><body><div class='footer'></div></body></html>");
    assert_eq(empty.items, []);
    assert_eq(empty.next, ());
}