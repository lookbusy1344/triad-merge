//! The shortest prefixes that name a commit, as jj highlights and accepts them: unique among
//! the commits of `revsets.short-prefixes`, `jj log`'s commits by default, and in the whole
//! repository for a commit outside them (spec §6.5, `DESIGN.md` §I1).

use std::sync::Arc;

use jj_lib::commit::Commit;
use jj_lib::id_prefix::IdPrefixContext;
use jj_lib::revset::RevsetExtensions;
use pollster::FutureExt as _;
use vcs::{UniquePrefixes, VcsError};

use crate::{JjRepository, SHORT_ID, backend};

/// `hex` at [`SHORT_ID`] characters, or at `unique`, where fewer are ambiguous.
pub(crate) fn short(hex: &str, unique: usize) -> String {
    hex.get(..unique.max(SHORT_ID)).unwrap_or(hex).to_owned()
}

impl JjRepository {
    /// The commits among which a prefix is looked up first, read once for the operation the
    /// repository is at.
    pub(crate) fn prefixes(&self) -> &IdPrefixContext {
        self.prefixes.get_or_init(|| {
            self.scoped_prefixes().unwrap_or_else(|error| {
                // A prefix unique in the whole repository names the same commit, so a bad
                // `revsets.short-prefixes` costs longer prefixes and no wrong lookup.
                tracing::warn!(%error, "ID prefixes are looked up in the whole repository");
                IdPrefixContext::default()
            })
        })
    }

    fn scoped_prefixes(&self) -> Result<IdPrefixContext, VcsError> {
        let revsets = self.revsets()?;
        let context = IdPrefixContext::new(Arc::new(RevsetExtensions::default()));
        if revsets.short_prefixes.is_empty() {
            return Ok(context);
        }
        let scope = self.parse(&revsets.short_prefixes, &revsets)?;
        let context = context.disambiguate_within(scope);
        context
            .populate(self.repo.as_ref())
            .block_on()
            .map_err(backend("reading revsets.short-prefixes"))?;
        Ok(context)
    }

    /// How many characters of `commit`'s two IDs name it alone.
    pub(crate) fn unique_prefixes(&self, commit: &Commit) -> Result<UniquePrefixes, VcsError> {
        let repo = self.repo.as_ref();
        let index = self
            .prefixes()
            .populate(repo)
            .block_on()
            .map_err(backend("reading revsets.short-prefixes"))?;
        let change = index
            .shortest_change_prefix_len(repo, commit.change_id())
            .block_on()
            .map_err(backend("shortening a change ID"))?;
        let commit = index
            .shortest_commit_prefix_len(repo, commit.id())
            .block_on()
            .map_err(backend("shortening a commit ID"))?;
        Ok(UniquePrefixes { change: Some(change), commit: Some(commit) })
    }
}
