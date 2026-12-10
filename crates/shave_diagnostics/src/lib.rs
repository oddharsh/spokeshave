//! The error type every shave crate returns: a message and the byte range of
//! the source it points at.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    /// Byte offsets into the source, `start..end`.
    pub start: u32,
    pub end: u32,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>, start: u32, end: u32) -> Self {
        Self { message: message.into(), start, end }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}..{}", self.message, self.start, self.end)
    }
}
