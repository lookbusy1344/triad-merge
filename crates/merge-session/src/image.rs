//! Image files, which the image window shows side by side (spec §6.1). triad finds an image
//! by the signature at the start of its bytes, never by its file name.

use merge_core::text::BINARY_SNIFF_BYTES;

/// A raster image format that the image window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Tiff,
    Ico,
}

impl ImageFormat {
    /// The name of the format, as the image window shows it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Gif => "GIF",
            Self::Webp => "WebP",
            Self::Bmp => "BMP",
            Self::Tiff => "TIFF",
            Self::Ico => "ICO",
        }
    }
}

/// The PNG signature (PNG specification §5.2).
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The JPEG start-of-image marker and the first byte of the next marker (ITU T.81 §B.1.1.3).
const JPEG: &[u8] = b"\xff\xd8\xff";
const GIF87: &[u8] = b"GIF87a";
const GIF89: &[u8] = b"GIF89a";
/// A RIFF container: its tag, a 4-byte length, then the form type at [`WEBP_FORM_AT`].
const RIFF: &[u8] = b"RIFF";
const WEBP_FORM: &[u8] = b"WEBP";
const WEBP_FORM_AT: usize = 8;
const BMP: &[u8] = b"BM";
const TIFF_LITTLE: &[u8] = b"II*\0";
const TIFF_BIG: &[u8] = b"MM\0*";
/// An ICO header: reserved 0, then type 1.
const ICO: &[u8] = b"\0\0\x01\0";

/// The format of `bytes`, when they start with the signature of an [`ImageFormat`] and hold a
/// NUL byte in their first [`BINARY_SNIFF_BYTES`], as a binary file does (spec §4.1). The NUL
/// byte keeps a text file that starts with `BM` or `GIF89a` a text file.
#[must_use]
pub fn sniff(bytes: &[u8]) -> Option<ImageFormat> {
    let starts = |signature: &[u8]| bytes.starts_with(signature);
    let format = if starts(PNG) {
        ImageFormat::Png
    } else if starts(JPEG) {
        ImageFormat::Jpeg
    } else if starts(GIF87) || starts(GIF89) {
        ImageFormat::Gif
    } else if starts(RIFF)
        && bytes.get(WEBP_FORM_AT..).is_some_and(|rest| rest.starts_with(WEBP_FORM))
    {
        ImageFormat::Webp
    } else if starts(TIFF_LITTLE) || starts(TIFF_BIG) {
        ImageFormat::Tiff
    } else if starts(ICO) {
        ImageFormat::Ico
    } else if starts(BMP) {
        ImageFormat::Bmp
    } else {
        return None;
    };
    bytes.iter().take(BINARY_SNIFF_BYTES).any(|&byte| byte == 0).then_some(format)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `signature`, then a NUL byte, as the header of each format holds one.
    fn with_nul(signature: &[u8]) -> Vec<u8> {
        [signature, b"\0rest"].concat()
    }

    #[test]
    fn each_signature_names_its_format() {
        let cases: [(&[u8], ImageFormat); 9] = [
            (b"\x89PNG\r\n\x1a\n", ImageFormat::Png),
            (b"\xff\xd8\xff\xe0", ImageFormat::Jpeg),
            (b"GIF87a", ImageFormat::Gif),
            (b"GIF89a", ImageFormat::Gif),
            (b"RIFF\x24\x01\x01\x01WEBPVP8 ", ImageFormat::Webp),
            (b"BM", ImageFormat::Bmp),
            (b"II*\0", ImageFormat::Tiff),
            (b"MM\0*", ImageFormat::Tiff),
            (b"\0\0\x01\0", ImageFormat::Ico),
        ];
        for (signature, format) in cases {
            assert_eq!(sniff(&with_nul(signature)), Some(format), "{signature:?}");
        }
    }

    #[test]
    fn bytes_without_a_signature_are_no_image() {
        let cases: [&[u8]; 8] = [
            b"",
            b"\x89PNG\r\n\x1a",
            b"GIF88a\0",
            b"RIFF\0\0\0\0WAVEfmt ",
            b"RIFF\0\0",
            b"\0\0\x02\0",
            b"II+\0",
            b"text\0with a NUL",
        ];
        for bytes in cases {
            assert_eq!(sniff(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn a_signature_without_a_nul_byte_is_text() {
        assert_eq!(sniff(b"BMW 320i\n"), None);
        assert_eq!(sniff(b"GIF89a is a format\n"), None);
    }

    #[test]
    fn the_nul_byte_counts_only_in_the_first_sniff_bytes() {
        let at = |nul: usize| {
            let mut bytes = [b"BM".as_slice(), &[b'x'; BINARY_SNIFF_BYTES]].concat();
            bytes[nul] = 0;
            sniff(&bytes)
        };
        assert_eq!(at(BINARY_SNIFF_BYTES - 1), Some(ImageFormat::Bmp));
        assert_eq!(at(BINARY_SNIFF_BYTES), None);
    }
}
