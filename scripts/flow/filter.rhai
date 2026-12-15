// Keeps the items whose text matches a value, keeping their type.

fn node() {
    #{
        kind: "filter",
        title: "Filter",
        category: "Flow",
        description: "Keeps the items whose text matches `value`.\n\
        \n\
        `mode` sets how the text must match: contain `value`, be equal to it, start or end with it. \
        `invert` keeps the items that do not match instead.\n\
        \n\
        An empty `value` keeps every item.",
        inputs: ["items: [T]"],
        outputs: ["kept: [T]"],
        params: [
            #{ name: "value", value: "" },
            #{ name: "mode", value: "contains", choices: ["contains", "equals", "starts_with", "ends_with"] },
            #{ name: "ignore_case", value: true },
            #{ name: "invert", value: false },
        ],
    }
}

fn run(items) {
    let value = param("value");
    if value == "" {
        report(`${items.len()} of ${items.len()} kept (empty value)`);
        return items;
    }
    let mode = param("mode");
    let ignore_case = param("ignore_case");
    let invert = param("invert");
    let kept = items.filter(|item| matches(`${item}`, value, mode, ignore_case) != invert);
    report(`${kept.len()} of ${items.len()} kept`);
    kept
}

// Whether `text` matches `value` according to `mode`.
fn matches(text, value, mode, ignore_case) {
    if ignore_case {
        text = text.to_lower();
        value = value.to_lower();
    }
    switch mode {
        "contains" => text.contains(value),
        "equals" => text == value,
        "starts_with" => text.starts_with(value),
        "ends_with" => text.ends_with(value),
        _ => throw "unknown mode `" + mode + "`",
    }
}

fn test() {
    let text = "ESEMPIO MARIO\n\tVIA DI PROVA, 1";

    assert(matches(text, "mario", "contains", true));
    assert(!matches(text, "mario", "contains", false), "case-sensitive");
    assert(matches(text, "MARIO", "contains", false));
    assert(!matches(text, "rossi", "contains", true));

    assert(matches("Roma", "roma", "equals", true));
    assert(!matches("Roma", "roma", "equals", false), "case-sensitive");
    assert(!matches("Roma Nord", "roma", "equals", true), "equals is not contains");

    assert(matches(text, "esempio", "starts_with", true));
    assert(!matches(text, "mario", "starts_with", true));

    assert(matches(text, "prova, 1", "ends_with", true));
    assert(!matches(text, "esempio", "ends_with", true));

    // The original strings are not changed.
    let value = "MARIO";
    matches(text, value, "contains", true);
    assert_eq(value, "MARIO");

    let failed = false;
    try { matches(text, "x", "regex", true); } catch { failed = true; }
    assert(failed, "unknown modes are refused");
}