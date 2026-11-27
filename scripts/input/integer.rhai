// A constant integer.

fn node() {
    #{
        kind: "integer",
        title: "Integer",
        category: "Input",
        description: "A constant integer value.",
        outputs: ["integer: Integer"],
        params: [#{ name: "value", value: 0 }],
    }
}

fn run() {
    param("value")
}
