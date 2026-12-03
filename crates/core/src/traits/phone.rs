use crate::graph::Ref;

/// Values carrying phone numbers, e.g. to search who they belong to.
pub trait Phone {
    /// The phone numbers, possibly none.
    fn phones(&self) -> &[String];
}

/// A text is a single phone number (none if blank).
impl Phone for String {
    fn phones(&self) -> &[String] {
        if self.trim().is_empty() {
            &[]
        } else {
            std::slice::from_ref(self)
        }
    }
}

impl<C: Phone + ?Sized> Phone for Ref<C> {
    fn phones(&self) -> &[String] {
        (**self).phones()
    }
}

crate::capability!(dyn Phone => "Phone");
