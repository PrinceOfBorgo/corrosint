use {
    crate::graph::{Context, Generic, InputsOf, Many, Node, NodeInfo, One, OutputsOf, ParamSpec},
    anyhow::{Result, bail},
};

/// Picks one item of a list, keeping its type.
pub struct Select;

impl Node for Select {
    const INFO: NodeInfo = NodeInfo::new("select", "Select")
        .category("Flow")
        .description("Picks the item at `index` (negative values count from the end).")
        .inputs(&["items"])
        .outputs(&["item"])
        .params(&[ParamSpec::integer("index", 0)]);

    type Inputs = (Many<Generic>,);
    type Outputs = (One<Generic>,);

    async fn run(&self, (items,): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        let index = ctx.integer("index");
        let resolved = if index < 0 {
            items.len().checked_sub(index.unsigned_abs() as usize)
        } else {
            Some(index as usize)
        };
        match resolved.and_then(|i| items.get(i)) {
            Some(item) => Ok((item.clone(),)),
            None => bail!("index {index} out of range ({} items)", items.len()),
        }
    }
}
