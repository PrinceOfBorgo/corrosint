use crate::Address;

#[derive(Debug, Clone)]
pub struct PagineBiancheResult {
    pub(super) name: String,
    pub(super) address: String,
    pub(super) phones: Vec<String>,
    pub(super) url: Option<String>,
}

impl PagineBiancheResult {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn phones(&self) -> &[String] {
        &self.phones
    }

    /// Detail page of the listing.
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }
}

impl Address for PagineBiancheResult {
    fn address(&self) -> &str {
        &self.address
    }
}

impl std::fmt::Display for PagineBiancheResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}\n\t{}", self.name(), self.address())?;
        if !self.phones.is_empty() {
            write!(f, "\n\t{}", self.phones.join(", "))?;
        }
        Ok(())
    }
}