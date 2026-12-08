# Node scripts

Every node of the graph is a [Rhai](https://rhai.rs/book/) script in this
directory. Editing a script, for example because a website changed its HTML,
needs no rebuild. Press **F5** (or *File → Reload scripts*) in the GUI to load
the changes.

- Scripts are loaded recursively, in path order, which is also the order of
  the node menus. Subdirectories are only used for organization.
- The directory is found through `CORROSINT_SCRIPTS`, otherwise `scripts/` in the
  current directory, next to the executable, or in one of its parents.
- Load errors appear in the GUI's *Scripts* panel and on stderr. A script that
  breaks on reload keeps its last working version.
- A file that declares neither `node()` nor `types()` is a library. It isn't
  loaded as a node, but other scripts can `import` it (see
  `google/google.rhai`). Import paths are relative to this directory.

## A node

```rust
fn node() {
    #{
        kind: "pagine_bianche",           // stable id, saved in graphs: never change it
        title: "Pagine Bianche",          // defaults to `kind`; users can rename each node in a graph
                                          // (the label is not visible to the script)
        category: "Search",               // node menu; defaults to "General"
        description: "Shown as a tooltip.",
        inputs: ["query: Text", "location: Option<Text>"],
        outputs: ["results: [Pagine Bianche result]"],
        params: [
            #{ name: "mode", value: "people", choices: ["people", "businesses", "phone", "address"] },
            #{ name: "max_results", value: 200 },
        ],
    }
}

// One argument per input, in order.
fn run(query, location) {
    let mode = param("mode");
    // ...
    results
}
```

### Ports

Ports are declared as `"name: Type"`:

| Type        | Meaning                                                  |
| ----------- | -------------------------------------------------------- |
| `X`         | exactly one value                                        |
| `Option<X>` | zero or one value (`()` when not connected), inputs only |
| `[X]`       | any number of values (an array), wires are concatenated  |

`X` can be:

- a built-in type: `Text`, `Integer`, `Float` or `Bool`;
- a record type declared in any script (see below);
- `impl Display`, `impl Address`, `impl Position` or `impl Phone`, meaning
  any type with that capability (inputs only). `Text` provides `Display`,
  `Address` and `Phone` (the text is the address, or the phone number);
- `T`, the node's type variable. Outputs of type `T` get the type of the
  values connected to the `T` inputs, and must return those input items.

### Parameters

`#{ name: "...", value: ..., secret: false }`. The type of `value` sets the
type of the parameter (`Text`, `Integer`, `Float` or `Bool`) and the editor
the GUI shows. `secret: true` hides the text, for example for API keys.
`choices: ["a", "b"]` restricts a text parameter to those values, shown as a
drop-down list; `value` must be one of them. Read parameters with
`param("name")`.

Every parameter is also an optional input of the node, of its type, after the
declared inputs. A value arriving there replaces the one set in the node, and
is what `param` returns (the node fails if it is not one of the `choices`).
Parameters and inputs can't share a name.

### Inputs and outputs

- Inputs of built-in types arrive as Rhai strings, integers, floats and bools.
  All other inputs arrive as **items** (see below).
- With one output, `run` returns its value. With several outputs, it returns a
  map with one entry per output name. Sinks (no outputs) return nothing.
- Values for built-in outputs are Rhai values of that type (`Float` also
  accepts integers). Values for record outputs are maps of fields. Items
  received as inputs can be returned unchanged.
- `throw "message"` makes the node fail with that message.

## Record types

Scripts declare the data types they produce in `types()`:

```rust
fn types() {
    [
        #{
            name: "Person",
            display: |r| r.name + "\n\t" + r.street,
            address: |r| r.street,          // optional
            position: |r| r.position,       // optional: #{ lat, lng } or ()
            phones: |r| r.phones,           // optional: a number, an array of numbers, or ()
        },
    ]
}
```

Each function is optional. If present, it gives the type the matching
capability: `Display` (shown in the GUI and accepted by Log), `Address`,
`Position` or `Phone` (given by `phones`; blank numbers are dropped). The
functions receive the map of fields returned by `run`, and are evaluated
when the value is produced. Type names must be unique across all scripts.

Scripts can share code through libraries: for example, the Pagine Bianche and
Pagine Gialle nodes parse their result pages with `search/pagine.rhai`.

## Tests

Any script, libraries included, can define `fn test()`. `cargo test` runs the
tests of every script in this directory, and fails naming the script, the line
and the values that differ. Scraper tests parse saved pages, so a change of the
site's HTML shows up as a failing test once the saved page is updated:

```rust
fn test() {
    let page = parse_page(read_file("search/fixtures/pagine_results.html"));
    assert_eq(page.items.len(), 3);
    assert_eq(page.items[0].name, "ROSSI MARIO");
}
```

- Test helper functions such as `parse_page` or `search_url`, not `run`:
  `param()` and `report()` only work while a node runs.
- Don't use the network: tests must give the same result every time, without
  depending on the sites.
- Save pages (`.html`, `.json`, ...) in a `fixtures` folder next to the script,
  and remove personal data you don't need from them. They must not end in
  `.rhai`, or they would be loaded as scripts.
- A record type's functions can be tested too:
  `types()[0].display.call(#{ name: "..", .. })`.

## Items

Values received through inputs that are not of a built-in type:

| Expression                          | Result                                 |
| ----------------------------------- | -------------------------------------- |
| `` `${item}` ``, `item.to_string()` | text (`Display`)                       |
| `item.address()`                    | address (`Address`)                    |
| `item.position()`                   | `#{ lat, lng }` or `()` (`Position`)   |
| `item.phones()`                     | array of phone numbers (`Phone`)       |
| `item.type_name()`                  | name of its type                       |
| `item.field`, `item["field"]`       | a field of a record (error if missing) |
| `item.fields()`                     | all the fields of a record, as a map   |

## Functions available to scripts

On top of [Rhai's standard library](https://rhai.rs/book/ref/index.html):

| Function                                  | Description                                                                                     |
| ----------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `param(name)`                             | value of a parameter of the node                                                                |
| `report(text)`                            | message shown under the node in the GUI                                                         |
| `print(text)`                             | writes to the standard output                                                                   |
| `http_get(url)`, `http_get(url, headers)` | body of the response (fails on error statuses); browser user agent                              |
| `http_post(url, body, headers)`           | body of the response (fails on error statuses, with the response body in the error)             |
| `parse_json(text)`                        | JSON object to a map                                                                            |
| `url_encode(text)`                        | percent-encodes a URL component                                                                 |
| `url_join(base, url)`                     | resolves a relative URL                                                                         |
| `parse_html(text)`                        | parsed document (see below)                                                                     |
| `sleep(ms)`                               | pauses, e.g. between page requests                                                              |
| `env(name)`                               | environment variable, or entry of `.env`, or `()`                                               |
| `join(array, separator)`                  | joins the items of an array into a string                                                       |
| `open_url(url)`                           | opens a URL in the browser                                                                      |
| `show_map(markers)`                       | map in the browser (items with a position, or `#{ lat, lng, label }`); returns the marker count |

HTML documents and elements:

| Method                             | Result                                          |
| ---------------------------------- | ----------------------------------------------- |
| `node.select(css)`                 | array of the elements matching the CSS selector |
| `node.select_first(css)`           | first matching element, or `()`                 |
| `node.text()`                      | text content, whitespace collapsed              |
| `node.text(css)`                   | text of the first match, or `""`                |
| `node.texts(css)`                  | non-empty texts of all the matches              |
| `node.attr(name)`                  | attribute value, or `()`                        |
| `node.attr(css, name)`             | attribute of the first match, or `()`           |
| `node.html()`, `node.inner_html()` | outer/inner HTML                                |

For tests and data files:

| Function                                                  | Description                                                                                                                                         |
| --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `assert(condition)`, `assert(condition, message)`         | fails if `condition` is false                                                                                                                       |
| `assert_eq(actual, expected)`, `assert_eq(a, e, message)` | fails if the values differ, showing both; arrays and maps are compared item by item, values of different types (e.g. `1` and `1.0`) are never equal |
| `read_file(path)`                                         | text of a file, e.g. a saved page; `path` is relative to the scripts directory and cannot leave it (no `..`)                                        |

## Rhai pitfalls

- Escapes such as `\n` are **not** processed in backtick strings. Use
  `"\n"`: `` `${a}` + "\n" + `${b}` ``.
- Functions can't see top-level constants directly. Use `global::NAME`.
- Some string methods change the string in place and return nothing, for
  example `s.trim()` and `s.replace(a, b)`. Copy the string first if you need
  the original.
- `default` is a reserved word, which is why parameters use `value`.
- `a?.b` and `a ?? b` handle `()` (missing values).
