// Prints items to the standard output and reports them to the frontend.

fn node() {
    #{
        kind: "log",
        title: "Log",
        category: "Output",
        description: "Writes every item to the standard output.",
        inputs: ["items: [impl Display]"],
    }
}

fn run(items) {
    let text = "";
    for item in items {
        print(`${item}`);
        text += `${item}` + "\n";
    }
    report(text);
}
