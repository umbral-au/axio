use std::io;

/// The largest encoded request body.
pub const REQUEST_LIMIT: usize = 16 * 1024 * 1024;

/// Fails the write that would pass the request limit, so an oversized
/// transcript is refused without building the whole body.
pub struct Bounded(pub Vec<u8>);

impl io::Write for Bounded {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > REQUEST_LIMIT - self.0.len() {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
