// A constant text.

fn node() {
    #{
        kind: "text",
        title: "Text",
        category: "Input",
        description: "A constant text value.",
        outputs: ["text: Text"],
        params: [#{ name: "value", value: "" }],
    }
}

fn run() {
    param("value")
}
