// Picks one item of a list, keeping its type.

fn node() {
    #{
        kind: "select",
        title: "Select",
        category: "Flow",
        description: "Picks the item at `index` (negative values count from the end).",
        inputs: ["items: [T]"],
        outputs: ["item: T"],
        params: [#{ name: "index", value: 0 }],
    }
}

fn run(items) {
    items[position(items.len(), param("index"))]
}

// The position of the item at `index` in a list of `len` items.
fn position(len, index) {
    let position = if index < 0 { len + index } else { index };
    if position < 0 || position >= len {
        throw `index ${index} out of range (${len} items)`;
    }
    position
}

fn test() {
    assert_eq(position(3, 0), 0);
    assert_eq(position(3, 2), 2);
    assert_eq(position(3, -1), 2, "negative indexes count from the end");
    assert_eq(position(3, -3), 0);

    for invalid in [[3, 3], [3, -4], [0, 0], [0, -1]] {
        let message = "";
        try { position(invalid[0], invalid[1]); } catch (error) { message = error; }
        assert_eq(message, `index ${invalid[1]} out of range (${invalid[0]} items)`);
    }
}
