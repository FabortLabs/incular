//! The one reader every still-image codec decodes from.
//!
//! The codecs are generic over their reader, so each reader type compiles
//! another copy of the PNG, JPEG, GIF and WebP decoders into the app.

use std::io::{self, BufRead, Read, Seek, SeekFrom};

/// Borrowed encoded bytes, optionally behind a small synthetic header: a frame
/// of an animated WebP is decoded as a still WebP without copying it.
pub(crate) struct EncodedReader<'a> {
    header: &'a [u8],
    data: &'a [u8],
    /// What is left of the part being read. It moves on to `data` as soon as
    /// the header is used up, so it is only empty at the end.
    unread: &'a [u8],
    in_header: bool,
    /// How far a seek went beyond the end.
    beyond: u64,
}

impl<'a> EncodedReader<'a> {
    pub(crate) const fn new(data: &'a [u8]) -> Self {
        Self::with_header(&[], data)
    }

    /// Reads `header` ahead of `data`.
    pub(crate) const fn with_header(header: &'a [u8], data: &'a [u8]) -> Self {
        let in_header = !header.is_empty();
        Self {
            header,
            data,
            unread: if in_header { header } else { data },
            in_header,
            beyond: 0,
        }
    }

    const fn end(&self) -> u64 {
        self.header.len() as u64 + self.data.len() as u64
    }

    fn position(&self) -> u64 {
        let after = if self.in_header { self.data.len() } else { 0 };
        self.end() - (self.unread.len() + after) as u64 + self.beyond
    }

    #[inline]
    fn advance(&mut self, amount: usize) {
        self.unread = self.unread.get(amount..).unwrap_or_default();
        if self.unread.is_empty() && self.in_header {
            self.in_header = false;
            self.unread = self.data;
        }
    }
}

impl BufRead for EncodedReader<'_> {
    #[inline]
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        Ok(self.unread)
    }

    #[inline]
    fn consume(&mut self, amount: usize) {
        self.advance(amount);
    }
}

impl Read for EncodedReader<'_> {
    #[inline]
    fn read(&mut self, destination: &mut [u8]) -> io::Result<usize> {
        let count = self.unread.len().min(destination.len());
        destination[..count].copy_from_slice(&self.unread[..count]);
        self.advance(count);
        Ok(count)
    }

    #[inline]
    fn read_exact(&mut self, mut destination: &mut [u8]) -> io::Result<()> {
        if self.in_header {
            let count = self.read(destination)?;
            destination = &mut destination[count..];
        }
        self.unread.read_exact(destination)
    }
}

impl Seek for EncodedReader<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let position = match from {
            SeekFrom::Start(position) => Some(position),
            SeekFrom::End(offset) => self.end().checked_add_signed(offset),
            SeekFrom::Current(offset) => self.position().checked_add_signed(offset),
        }
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let header = self.header.len() as u64;
        self.in_header = position < header;
        self.unread = if self.in_header {
            &self.header[position as usize..]
        } else {
            let offset = (position - header).min(self.data.len() as u64);
            &self.data[offset as usize..]
        };
        self.beyond = position.saturating_sub(self.end());
        Ok(position)
    }
}
