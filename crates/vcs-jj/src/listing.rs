//! The token of a listing (spec §7.5.3, §7.5.7): the operation that the listing read, and a
//! digest. For `absorb` and `split`, the digest is of the source and of the changes in order.
//! For `converge`, it is of one divergent change and its copies. A write or a window with a
//! token refuses another listing at the same operation.

use merge_content::digest;

use crate::{JjError, SHORT_ID};

/// The character between the operation and the digest.
const SEPARATOR: char = '-';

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
    /// [`JjError::NotListingToken`] when `token` has no digest.
    pub(crate) fn parse(token: &'a str) -> Result<Self, JjError> {
        token
            .rsplit_once(SEPARATOR)
            .filter(|(operation, digest)| !operation.is_empty() && digest::is_digest(digest))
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
    let operation = operation.get(..SHORT_ID).unwrap_or(operation);
    format!("{operation}{SEPARATOR}{digest}")
}

#[cfg(test)]
mod tests {
    use super::*;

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
