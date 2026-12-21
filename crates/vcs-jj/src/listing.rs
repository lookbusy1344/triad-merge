//! The token of a listing of `absorb` or `split` (spec §7.5.3): the operation that the
//! listing read, and a digest of its source and of its changes in order. A write with a
//! token refuses a listing of another source or of other paths at the same operation.

use crate::JjError;

/// The character between the operation and the digest.
const SEPARATOR: char = '-';

/// The hex digits of a digest.
const DIGEST_LEN: usize = 16;

/// The offset basis of 64-bit FNV-1a.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The prime of 64-bit FNV-1a.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// A token that `--listed-at` gives: an operation ID or its prefix, and a digest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ListedAt<'a> {
    pub(crate) token: &'a str,
    pub(crate) operation: &'a str,
    pub(crate) digest: &'a str,
}

impl<'a> ListedAt<'a> {
    /// Parse `token`, as [`token`] writes it.
    ///
    /// # Errors
    ///
    /// [`JjError::NotListingToken`] when `token` has no digest of [`DIGEST_LEN`] hex digits.
    pub(crate) fn parse(token: &'a str) -> Result<Self, JjError> {
        token
            .rsplit_once(SEPARATOR)
            .filter(|(operation, digest)| {
                !operation.is_empty()
                    && digest.len() == DIGEST_LEN
                    && digest.bytes().all(|b| b.is_ascii_hexdigit())
            })
            .map(|(operation, digest)| Self { token, operation, digest })
            .ok_or_else(|| JjError::NotListingToken(token.to_owned()))
    }

    /// Refuse a listing whose digest is `digest`, when it is another listing.
    ///
    /// # Errors
    ///
    /// [`JjError::ListingChanged`] when `digest` differs from the digest of the token.
    pub(crate) fn agrees(&self, digest: &str) -> Result<(), JjError> {
        if self.digest == digest {
            Ok(())
        } else {
            Err(JjError::ListingChanged(self.token.to_owned()))
        }
    }
}

/// The token of a listing at `operation` whose digest is `digest`.
pub(crate) fn token(operation: &str, digest: &str) -> String {
    format!("{operation}{SEPARATOR}{digest}")
}

/// A digest of a sequence of fields. Each field holds its length, so two sequences of the same
/// bytes with other limits give other digests.
pub(crate) struct Digest(u64);

impl Digest {
    pub(crate) fn new() -> Self {
        Self(FNV_OFFSET)
    }

    /// Add `field` to the digest.
    pub(crate) fn field(&mut self, field: &[u8]) -> &mut Self {
        let len = u64::try_from(field.len()).unwrap_or(u64::MAX);
        for byte in len.to_le_bytes().iter().chain(field) {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
        self
    }

    /// Add `number` to the digest.
    pub(crate) fn number(&mut self, number: usize) -> &mut Self {
        let number = u64::try_from(number).unwrap_or(u64::MAX);
        self.field(&number.to_le_bytes())
    }

    /// The digest as [`DIGEST_LEN`] lowercase hex digits.
    pub(crate) fn hex(&self) -> String {
        format!("{:0width$x}", self.0, width = DIGEST_LEN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_with_other_limits_give_other_digests() {
        let ab_c = Digest::new().field(b"ab").field(b"c").hex();
        let a_bc = Digest::new().field(b"a").field(b"bc").hex();
        assert_ne!(ab_c, a_bc);
    }

    #[test]
    fn a_token_parses_to_its_operation_and_digest() {
        assert_eq!(
            ListedAt::parse("0123abcd-00112233aabbccdd").expect("a token"),
            ListedAt {
                token: "0123abcd-00112233aabbccdd",
                operation: "0123abcd",
                digest: "00112233aabbccdd"
            }
        );
    }

    #[test]
    fn a_token_without_a_digest_of_sixteen_hex_digits_is_refused() {
        for token in [
            "0123abcd",
            "0123abcd-",
            "-00112233aabbccdd",
            "0123abcd-00112233aabbccdz",
            "0123abcd-00112233aabbcc",
        ] {
            assert_eq!(
                ListedAt::parse(token).expect_err("no token").to_string(),
                format!("{token} is not the token of a listing; list the changes again"),
                "{token}"
            );
        }
    }
}
