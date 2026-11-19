use {
    crate::graph::{Context, InputsOf, Node, NodeInfo, One, OutputsOf, ParamSpec},
    anyhow::Result,
};

/// A constant text.
pub struct Text;

impl Node for Text {
    const INFO: NodeInfo = NodeInfo::new("text", "Text")
        .category("Input")
        .description("A constant text value.")
        .outputs(&["text"])
        .params(&[ParamSpec::text("value", "")]);

    type Inputs = ();
    type Outputs = (One<String>,);

    async fn run(&self, (): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        Ok((ctx.text("value"),))
    }
}
