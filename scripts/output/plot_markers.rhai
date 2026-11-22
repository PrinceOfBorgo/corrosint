// Opens the positions on a map.

fn node() {
    #{
        kind: "plot_markers",
        title: "Plot markers",
        category: "Output",
        description: "Opens a map in the browser (OpenStreetMap) with a marker for every position; each marker links to Google Maps.",
        inputs: ["positions: [impl Position]"],
    }
}

fn run(positions) {
    let count = show_map(positions);
    report(`Plotted ${count} markers`);
}
