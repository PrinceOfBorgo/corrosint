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
    let index = param("index");
    let position = if index < 0 { items.len() + index } else { index };
    if position < 0 || position >= items.len() {
        throw `index ${index} out of range (${items.len()} items)`;
    }
    items[position]
}
