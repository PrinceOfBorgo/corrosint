use crate::graph::Ref;

pub trait Address: std::fmt::Display {
    fn address(&self) -> &str;
}

impl Address for String {
    fn address(&self) -> &str {
        self
    }
}

impl<C: Address + ?Sized> Address for Ref<C> {
    fn address(&self) -> &str {
        (**self).address()
    }
}

crate::capability!(dyn Address => "Address");
