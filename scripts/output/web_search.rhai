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
    let max_tabs = param("max_tabs");
    let opened = 0;
    for query in queries {
        if opened >= max_tabs {
            break;
        }
        let url = param("url");
        url.replace("{}", url_encode(`${query}`));
        open_url(url);
        report(url);
        opened += 1;
    }
}
