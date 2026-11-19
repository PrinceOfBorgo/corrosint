//! Sinks: nodes without outputs that perform side effects.

use {
    crate::{
        SearchEngine, TryToLatLng,
        graph::{Context, InputsOf, Many, Node, NodeInfo, OutputsOf, ParamSpec},
        log::LogEngine,
        plot_markers::PlotMarkersEngine,
    },
    anyhow::Result,
    std::{fmt::Display, io::BufWriter},
    urlencoding::encode,
};

/// Prints items to stdout and reports them to the frontend.
pub struct Log;

impl Node for Log {
    const INFO: NodeInfo = NodeInfo::new("log", "Log")
        .category("Output")
        .description("Writes every item to the standard output.")
        .inputs(&["items"]);

    type Inputs = (Many<dyn Display>,);
    type Outputs = ();

    async fn run(&self, (items,): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        let mut engine = LogEngine::new(BufWriter::new(Vec::new()));
        engine.search(&items).await?;
        let text = String::from_utf8_lossy(&engine.into_writer()?).into_owned();
        print!("{text}");
        ctx.report(text);
        Ok(())
    }
}

/// Opens the positions on Google Maps.
pub struct PlotMarkers;

impl Node for PlotMarkers {
    const INFO: NodeInfo = NodeInfo::new("plot_markers", "Plot markers")
        .category("Output")
        .description("Opens a map in the browser (OpenStreetMap) with a marker for every position; each marker links to Google Maps.")
        .inputs(&["positions"]);

    type Inputs = (Many<dyn TryToLatLng>,);
    type Outputs = ();

    async fn run(&self, (positions,): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        PlotMarkersEngine::new().search(&positions).await?;
        let count = positions.iter().filter_map(|p| p.try_to_latlng()).count();
        ctx.report(format!("Plotted {count} markers"));
        Ok(())
    }
}

/// Searches every item on the web.
pub struct WebSearch;

impl Node for WebSearch {
    const INFO: NodeInfo = NodeInfo::new("web_search", "Web search")
        .category("Output")
        .description("Opens a browser search for every item (`{}` in the URL is replaced by the item).")
        .inputs(&["queries"])
        .params(&[
            ParamSpec::text("url", "https://www.google.com/search?q={}"),
            ParamSpec::integer("max_tabs", 5),
        ]);

    type Inputs = (Many<dyn Display>,);
    type Outputs = ();

    async fn run(&self, (queries,): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        let template = ctx.text("url");
        let max_tabs = ctx.integer("max_tabs").max(0) as usize;
        for query in queries.iter().take(max_tabs) {
            let url = template.replace("{}", &encode(&query.to_string()));
            webbrowser::open(&url)?;
            ctx.report(url);
        }
        Ok(())
    }
}
