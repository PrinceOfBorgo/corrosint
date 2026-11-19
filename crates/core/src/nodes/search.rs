use {
    crate::{
        SearchEngine,
        graph::{Context, InputsOf, Many, Node, NodeInfo, One, OutputsOf, ParamSpec},
        pagine_bianche::{PagineBiancheEngine, PagineBiancheInput, PagineBiancheResult},
    },
    anyhow::Result,
};

/// People search on paginebianche.it.
pub struct PagineBianche;

impl Node for PagineBianche {
    const INFO: NodeInfo = NodeInfo::new("pagine_bianche", "Pagine Bianche")
        .category("Search")
        .description(
            "Searches people by name and location on paginebianche.it, \
             following the result pages (25 results each, 200 at most).",
        )
        .inputs(&["name", "location"])
        .outputs(&["results"])
        .params(&[ParamSpec::integer(
            "max_results",
            PagineBiancheInput::ALL_RESULTS as i64,
        )]);

    type Inputs = (One<String>, One<String>);
    type Outputs = (Many<PagineBiancheResult>,);

    async fn run(&self, (name, location): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        let input = PagineBiancheInput {
            max_results: ctx.integer("max_results").max(0) as usize,
            ..PagineBiancheInput::new(name.as_str(), location.as_str())
        };
        let results = PagineBiancheEngine.search(&input).await?;
        ctx.report(format!("{} results", results.len()));
        Ok((results,))
    }
}