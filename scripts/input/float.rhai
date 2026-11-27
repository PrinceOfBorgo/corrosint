// A constant float.

fn node() {
    #{
        kind: "float",
        title: "Float",
        category: "Input",
        description: "A constant float value.",
        outputs: ["float: Float"],
        params: [#{ name: "value", value: 0.0 }],
    }
}

fn run() {
    param("value")
}
