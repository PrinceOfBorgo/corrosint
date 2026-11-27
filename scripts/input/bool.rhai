// A constant boolean.

fn node() {
    #{
        kind: "bool",
        title: "Bool",
        category: "Input",
        description: "A constant boolean value.",
        outputs: ["bool: Bool"],
        params: [#{ name: "value", value: false }],
    }
}

fn run() {
    param("value")
}
