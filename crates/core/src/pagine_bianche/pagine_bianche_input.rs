#[derive(Debug, Clone)]
pub struct PagineBiancheInput {
    pub name: String,
    pub location: String,
    /// Results are fetched page by page (25 per page) up to this many.
    pub max_results: usize,
}

impl PagineBiancheInput {
    /// The site returns at most 200 results per search.
    pub const ALL_RESULTS: usize = 200;

    /// Searches for every available result.
    pub fn new(name: impl Into<String>, location: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            location: location.into(),
            max_results: Self::ALL_RESULTS,
        }
    }
}
