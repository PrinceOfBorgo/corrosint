use {
    crate::SearchEngine,
    core::marker::PhantomData,
    std::io::{stdout, BufWriter, Stdout, Write},
};

pub struct LogEngine<Input: core::fmt::Display, Writer: Write> {
    buffer: BufWriter<Writer>,
    _phantom: PhantomData<Input>,
}

impl<Input: core::fmt::Display, Writer: Write> LogEngine<Input, Writer> {
    pub fn new(buffer: BufWriter<Writer>) -> Self {
        Self {
            buffer,
            _phantom: PhantomData,
        }
    }

    /// Flushes the buffer and returns the underlying writer.
    pub fn into_writer(self) -> std::io::Result<Writer> {
        self.buffer.into_inner().map_err(|e| e.into_error())
    }
}

impl<Input: core::fmt::Display> Default for LogEngine<Input, Stdout> {
    /// Default buffer: stdout
    fn default() -> Self {
        Self::new(BufWriter::new(stdout()))
    }
}

impl<Input, Writer> SearchEngine for LogEngine<Input, Writer>
where
    Input: core::fmt::Display + Send + Sync,
    Writer: Write + Send + Sync,
{
    type Input = Vec<Input>;
    type Output = Result<(), std::io::Error>;

    async fn search(&mut self, input: &Self::Input) -> Self::Output {
        for item in input {
            self.buffer.write_all(format!("{item}\n").as_bytes())?;
        }
        self.buffer.flush()
    }
}
