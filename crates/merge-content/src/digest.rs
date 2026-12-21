//! The digest in the token of a listing: `split` and `absorb` in jj, and `resolve --inspect`.
//! A later command with the token refuses a listing that differs. The digest is a check
//! against a mistake, so it is 64-bit FNV-1a and not a cryptographic hash.

/// The hex digits of a digest.
pub const DIGEST_LEN: usize = 16;

/// The offset basis of 64-bit FNV-1a.
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// The prime of 64-bit FNV-1a.
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// A digest of a sequence of fields. Each field holds its length, so two sequences of the
/// same bytes with other limits give other digests.
#[derive(Debug, Clone)]
pub struct Digest(u64);

impl Default for Digest {
    fn default() -> Self {
        Self(FNV_OFFSET)
    }
}

impl Digest {
    /// Add `field` to the digest.
    pub fn field(&mut self, field: &[u8]) -> &mut Self {
        let len = u64::try_from(field.len()).unwrap_or(u64::MAX);
        for byte in len.to_le_bytes().iter().chain(field) {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(FNV_PRIME);
        }
        self
    }

    /// Add `number` to the digest.
    pub fn number(&mut self, number: usize) -> &mut Self {
        let number = u64::try_from(number).unwrap_or(u64::MAX);
        self.field(&number.to_le_bytes())
    }

    /// The digest as [`DIGEST_LEN`] lowercase hex digits.
    #[must_use]
    pub fn hex(&self) -> String {
        format!("{:0width$x}", self.0, width = DIGEST_LEN)
    }
}

/// Whether `text` has the form of a digest: [`DIGEST_LEN`] hex digits.
#[must_use]
pub fn is_digest(text: &str) -> bool {
    text.len() == DIGEST_LEN && text.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_with_other_limits_give_other_digests() {
        let ab_c = Digest::default().field(b"ab").field(b"c").hex();
        let a_bc = Digest::default().field(b"a").field(b"bc").hex();
        assert_ne!(ab_c, a_bc);
    }
}
