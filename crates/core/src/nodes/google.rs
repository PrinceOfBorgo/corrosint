use {
    crate::{
        Address, SearchEngine, TryToLatLng,
        address_locator::{AddressLocatorEngine, LocatedAddress},
        env::Env,
        graph::{Context, InputsOf, Many, Node, NodeInfo, One, OutputsOf, ParamSpec},
        localities::{LocalitiesEngine, LocalitiesInput, LocalitiesResult},
    },
    anyhow::{Context as _, Result},
    google_maps::Client,
    uom::si::{f64::Length, length::kilometer},
};

const API_KEY_VAR: &str = "GOOGLE_API_KEY";

/// A Google Maps client.
pub struct GoogleClient;

impl Node for GoogleClient {
    const INFO: NodeInfo = NodeInfo::new("google_client", "Google client")
        .category("Google")
        .description("Google Maps client. An empty API key falls back to GOOGLE_API_KEY (environment or .env).")
        .outputs(&["client"])
        .params(&[ParamSpec::text("api_key", "").secret()]);

    type Inputs = ();
    type Outputs = (One<Client>,);

    async fn run(&self, (): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        let api_key = ctx.text("api_key");
        let api_key = if api_key.trim().is_empty() {
            std::env::var(API_KEY_VAR)
                .ok()
                .or_else(|| Env::from_file(".env").ok()?.get(API_KEY_VAR).cloned())
                .with_context(|| format!("no API key: set `api_key` or {API_KEY_VAR}"))?
        } else {
            api_key
        };
        Ok((Client::try_new(api_key)?,))
    }
}

/// Geocodes addresses.
pub struct AddressLocator;

impl Node for AddressLocator {
    const INFO: NodeInfo = NodeInfo::new("address_locator", "Address locator")
        .category("Google")
        .description("Geocodes every address with Google Maps.")
        .inputs(&["client", "addresses"])
        .outputs(&["locations"]);

    type Inputs = (One<Client>, Many<dyn Address>);
    type Outputs = (Many<LocatedAddress>,);

    async fn run(
        &self,
        (client, addresses): InputsOf<Self>,
        _: &Context,
    ) -> Result<OutputsOf<Self>> {
        let locations = AddressLocatorEngine::new(&client)
            .search(&addresses)
            .await?;
        Ok((locations,))
    }
}

/// Cities within a ring around a position.
pub struct Localities;

impl Node for Localities {
    const INFO: NodeInfo = NodeInfo::new("localities", "Localities")
        .category("Google")
        .description("Cities between the minimum and maximum radius around the center.")
        .inputs(&["client", "center"])
        .outputs(&["localities"])
        .params(&[
            ParamSpec::number("min_radius_km", 0.0),
            ParamSpec::number("max_radius_km", 10.0),
        ]);

    type Inputs = (One<Client>, One<dyn TryToLatLng>);
    type Outputs = (Many<LocalitiesResult>,);

    async fn run(&self, (client, center): InputsOf<Self>, ctx: &Context) -> Result<OutputsOf<Self>> {
        let center = *center
            .try_to_latlng()
            .context("the center has no coordinates")?;
        let input = LocalitiesInput::new(
            center,
            Length::new::<kilometer>(ctx.number("min_radius_km")),
            Length::new::<kilometer>(ctx.number("max_radius_km")),
        );
        Ok((LocalitiesEngine::new(&client).search(&input).await?,))
    }
}
