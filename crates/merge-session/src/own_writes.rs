//! The texts a diff window wrote, or is writing, to one side's file, and the text the file is
//! known to hold. The file watcher reports the window's own writes too; a change on disk that
//! matches one of these is not news. A save replaces only a text that the user knows of.

use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use merge_core::diff2::Rope;
use merge_core::text::{Encoding, Text};

/// A text as a file holds it. A clone shares the text.
#[derive(Debug, Clone)]
pub struct FileText {
    content: Content,
    encoding: Encoding,
}

#[derive(Debug, Clone)]
enum Content {
    /// The text of a pane.
    Rope(Rope),
    /// The text read from a file.
    Text(Text),
}

impl FileText {
    #[must_use]
    pub fn from_rope(text: Rope, encoding: Encoding) -> Self {
        Self { content: Content::Rope(text), encoding }
    }

    fn from_text(text: &Text) -> Self {
        Self { content: Content::Text(text.clone()), encoding: text.encoding() }
    }

    fn is(&self, text: &str, encoding: Encoding) -> bool {
        self.encoding == encoding
            && match &self.content {
                Content::Rope(rope) => *rope == text,
                Content::Text(held) => held.content() == text,
            }
    }

    /// Whether the file at `path` holds this text's bytes. The read stops at the first
    /// difference.
    pub(crate) fn is_in(&self, path: &Path) -> io::Result<bool> {
        let mut file = BufReader::new(File::open(path)?);
        let same = match &self.content {
            Content::Rope(rope) => self.reads_from(&mut file, rope.chunks()),
            Content::Text(text) => self.reads_from(&mut file, [text.content()]),
        }?;
        Ok(same && file.fill_buf()?.is_empty())
    }

    /// Whether `file` goes on with the byte order mark and then `chunks`, encoded.
    fn reads_from<'t>(
        &self,
        file: &mut impl BufRead,
        chunks: impl IntoIterator<Item = &'t str>,
    ) -> io::Result<bool> {
        if !continues_with(file, self.encoding.bom())? {
            return Ok(false);
        }
        for chunk in chunks {
            let bytes = self.encoding.encode_chunk(chunk).map_err(io::Error::other)?;
            if !continues_with(file, &bytes)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Take `bytes` from `file`. False at the first difference, the end of the file included.
fn continues_with(file: &mut impl BufRead, mut bytes: &[u8]) -> io::Result<bool> {
    while !bytes.is_empty() {
        let held = file.fill_buf()?;
        let len = held.len().min(bytes.len());
        if len == 0 || held[..len] != bytes[..len] {
            return Ok(false);
        }
        file.consume(len);
        bytes = &bytes[len..];
    }
    Ok(true)
}

/// A side's writes: those still running, and the last that landed.
#[derive(Debug)]
pub(crate) struct OwnWrites {
    /// Writes started and not landed, by the pane's change count when each was taken.
    running: Vec<(u64, FileText)>,
    landed: Option<FileText>,
    /// The last text of the file that the user saw or saved.
    known: FileText,
}

impl OwnWrites {
    /// No writes yet to a file that holds `known`.
    pub(crate) fn new(known: FileText) -> Self {
        Self { running: Vec::new(), landed: None, known }
    }

    /// A write of `text` taken at change count `changes` starts. It counts as the window's
    /// own from now, since the watcher can report it before its result arrives. The texts
    /// that the write can replace: the one known, and those of the writes before it.
    pub(crate) fn start(&mut self, changes: u64, text: FileText) -> Vec<FileText> {
        let expected =
            self.running.iter().map(|(_, text)| text).chain([&self.known]).cloned().collect();
        self.running.push((changes, text));
        expected
    }

    /// The write taken at `changes` ended; `ok` says whether it landed.
    pub(crate) fn ended(&mut self, changes: u64, ok: bool) {
        let Some(at) = self.running.iter().position(|(c, _)| *c == changes) else {
            return;
        };
        let (_, written) = self.running.remove(at);
        if ok {
            self.known = written.clone();
            self.landed = Some(written);
        }
    }

    /// The user knows that the file holds `known`, from a reload or an answer: the last
    /// write no longer describes it.
    pub(crate) fn seen(&mut self, known: FileText) {
        self.landed = None;
        self.known = known;
    }

    /// The user keeps the pane's text over `text`, read from the file.
    pub(crate) fn kept_over(&mut self, text: &Text) {
        self.seen(FileText::from_text(text));
    }

    /// Whether `text` in `encoding` is the last text of the file that the user saw or saved.
    pub(crate) fn knows(&self, text: &str, encoding: Encoding) -> bool {
        self.known.is(text, encoding)
    }

    /// Whether the file holding `text` in `encoding` is one of the window's own writes.
    pub(crate) fn holds(&self, text: &str, encoding: Encoding) -> bool {
        let own = |w: &FileText| w.is(text, encoding);
        self.landed.as_ref().is_some_and(own) || self.running.iter().any(|(_, w)| own(w))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf8(text: &str) -> FileText {
        FileText::from_rope(Rope::from(text), UTF8)
    }

    fn opened() -> OwnWrites {
        OwnWrites::new(utf8("a\n"))
    }

    const UTF8: Encoding = Encoding::Utf8;

    #[test]
    fn a_running_write_is_own_before_it_lands() {
        let mut writes = opened();
        writes.start(1, utf8("xa\n"));
        assert!(writes.holds("xa\n", UTF8));
        assert!(!writes.holds("a\n", UTF8));
    }

    #[test]
    fn a_landed_write_stays_own_until_a_reload() {
        let mut writes = opened();
        writes.start(1, utf8("xa\n"));
        writes.ended(1, true);
        assert!(writes.holds("xa\n", UTF8));
        writes.seen(utf8("z\n"));
        assert!(!writes.holds("xa\n", UTF8));
    }

    #[test]
    fn a_failed_write_is_not_own() {
        let mut writes = opened();
        writes.start(1, utf8("a\n"));
        writes.ended(1, true);
        writes.start(2, utf8("xa\n"));
        writes.ended(2, false);
        assert!(!writes.holds("xa\n", UTF8));
        assert!(writes.holds("a\n", UTF8), "the last landed write still is");
    }

    #[test]
    fn writes_end_by_their_change_count_in_any_order() {
        let mut writes = opened();
        writes.start(1, utf8("x\n"));
        writes.start(2, utf8("xy\n"));
        writes.ended(2, true);
        assert!(writes.holds("x\n", UTF8), "write 1 still runs");
        writes.ended(1, false);
        assert!(!writes.holds("x\n", UTF8));
        assert!(writes.holds("xy\n", UTF8));
    }

    #[test]
    fn the_encoding_must_match_too() {
        let mut writes = opened();
        writes.start(1, utf8("a\n"));
        assert!(!writes.holds("a\n", Encoding::Utf16Le));
    }
}
