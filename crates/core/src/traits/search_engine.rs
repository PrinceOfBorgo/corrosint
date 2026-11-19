pub trait SearchEngine {
    type Input;
    type Output;

    fn search(
        &mut self,
        input: &Self::Input,
    ) -> impl std::future::Future<Output = Self::Output> + Send;
}
