//! Implements support for [`Spans`] that mark locations in source code.

use std::{fmt, ops::Range};

use rowan::TextRange;

use crate::compile::FileId;

/// A location in source code.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Span {
    /// The start offset of the location, inclusive.
    start: usize,
    /// The end offset of the location, exclusive.
    end: usize,
    /// The file that this span references.
    file_id: FileId,
}

impl Span {
    /// Creates a `Span` from a start and an end.
    ///
    /// # Panics
    /// This function panics if `start > end`.
    pub fn from_start_end(start: usize, end: usize, file_id: FileId) -> Span {
        assert!(start <= end);
        Span {
            start,
            end,
            file_id,
        }
    }

    /// Computes whether `self` contains `other`.
    pub fn contains(self, other: Span) -> bool {
        // inclusive because of zero-width spans
        self.start <= other.start && other.end <= self.end
    }

    /// The range of text this span covers.
    pub fn range(self) -> Range<usize> {
        self.start..self.end
    }

    /// The file of this span.
    pub fn file_id(self) -> FileId {
        self.file_id
    }

    /// Joins the given spans together.
    pub fn join(self, other: Span) -> Span {
        assert_eq!(self.file_id, other.file_id);
        Span {
            start: std::cmp::min(self.start, other.start),
            end: std::cmp::max(self.end, other.end),
            file_id: self.file_id,
        }
    }
}

impl fmt::Debug for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}..{}@{:?}", self.start, self.end, self.file_id)
    }
}

impl From<(TextRange, FileId)> for Span {
    fn from((text_range, file_id): (TextRange, FileId)) -> Self {
        assert!(text_range.start() <= text_range.end());
        Span {
            start: usize::from(text_range.start()),
            end: usize::from(text_range.end()),
            file_id,
        }
    }
}
