use {
    super::{LocalitiesError, LocalitiesInput, LocalitiesResult},
    crate::SearchEngine,
    google_maps::{
        places::place_search::nearby_search::Request as NearbySearchRequest, GoogleMapsClient,
        PlaceType,
    },
    std::collections::HashSet,
    uom::si::length::meter,
};

pub struct LocalitiesEngine<'a> {
    client: &'a GoogleMapsClient,
}

impl<'a> LocalitiesEngine<'a> {
    pub fn new(client: &'a GoogleMapsClient) -> Self {
        Self { client }
    }
}

impl SearchEngine for LocalitiesEngine<'_> {
    type Input = LocalitiesInput;
    type Output = Result<Vec<LocalitiesResult>, LocalitiesError>;

    async fn search(
        &mut self,
        LocalitiesInput {
            center,
            min_radius,
            max_radius,
        }: &Self::Input,
    ) -> Self::Output {
        let location = *center;
        let min_radius_u32 = min_radius.get::<meter>() as u32;
        let max_radius_u32 = max_radius.get::<meter>() as u32;

        let max_radius_results = NearbySearchRequest::new(self.client, location, max_radius_u32)
            .with_type(PlaceType::Cities)
            .execute()
            .await?
            .results;

        let min_radius_place_ids: HashSet<Option<String>> = if min_radius_u32 > 0 {
            NearbySearchRequest::new(self.client, location, min_radius_u32)
                .with_type(PlaceType::Cities)
                .execute()
                .await?
                .results
                .into_iter()
                .map(|place| place.place_id)
                .collect()
        } else {
            HashSet::new()
        };

        let results = max_radius_results
            .into_iter()
            .filter(|place| !min_radius_place_ids.contains(&place.place_id))
            .map(|place| LocalitiesResult { place })
            .collect();

        Ok(results)
    }
}
