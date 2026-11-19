use {
    super::{AddressLocatorError, AddressLocatorResult},
    crate::{Address, SearchEngine},
    google_maps::GoogleMapsClient,
    std::marker::PhantomData,
};

pub struct AddressLocatorEngine<'a, Input: Address> {
    client: &'a GoogleMapsClient,
    _phantom: PhantomData<Input>,
}

impl<'a, Input: Address> AddressLocatorEngine<'a, Input> {
    pub fn new(client: &'a GoogleMapsClient) -> Self {
        Self {
            client,
            _phantom: PhantomData,
        }
    }
}

impl<Input: Address + Clone + Send + Sync> SearchEngine for AddressLocatorEngine<'_, Input> {
    type Input = Vec<Input>;
    type Output = Result<Vec<AddressLocatorResult<Input>>, AddressLocatorError>;

    async fn search(&mut self, input: &Self::Input) -> Self::Output {
        let mut results = vec![];

        for info in input.iter().cloned() {
            let address = info.address();
            if let Some(geocode) = self
                .client
                .geocoding()
                .with_address(address)
                .execute()
                .await?
                .results
                .first()
                .cloned()
            {
                results.push(AddressLocatorResult { info, geocode })
            } else {
                continue;
            }
        }

        Ok(results)
    }
}
