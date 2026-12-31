//! The session side of the jj-native commands (spec §7.5): each
//! opens the jj repository holding the working directory and refuses any other.

use std::path::Path;

use camino::{Utf8Path, Utf8PathBuf};
use vcs::{RepoKind, Repository as _, VcsError};
use vcs_git::GitRepository;
/// The refusals of `split` in git.
pub use vcs_git::split::GitSplitError;
use vcs_jj::JjRepository;
pub use vcs_jj::PartsError;
/// The reports the front ends show.
pub use vcs_jj::{
    AbsorbHunk, AbsorbRequest, Absorbed, ChangeVersion, CommitEffect, Destination, Evolog,
    FileVersion, Goes, HunkChoice, Interdiff, JjError, OldSide, Origin, Rewrite, SHORT_ID,
    StackCommit, StackPath, Stay, Undoable, Undone, VersionOperation, VersionState,
};
pub use vcs_jj::{
    ChangeChoices, ConvergeAllRequest, ConvergeAuthor, ConvergeMode, ConvergeOutcome,
    ConvergeProposal, ConvergeRequest, ConvergeValue, Converged, ConvergedAll, ConvergedChange,
    DescriptionChoice, Divergences, DivergentChange, DivergentCopy, Found, MergedFile,
    NumberedLabel, Outside, OutsideReason, ProposalRequest, Solution,
};
pub use vcs_jj::{
    ChangeKind, LineSide, LineTo, Placement, Split, SplitChange, SplitRequest, SplitState,
};

use crate::repository::Discovery;
use crate::resolve::ResolveError;

/// What a form that works on a repository listed before its window opened: the window shows it
/// first and lists again only on a refresh.
#[derive(Debug)]
pub enum Listing {
    Stack(Stacked),
    Absorb(Absorbed),
    Split(Split),
    History(FileHistory),
    Evolog(Evolog),
    Converge(Divergences),
    Interdiff(crate::native::InterdiffListing),
    InterdiffFile(crate::native::InterdiffFile),
    /// The changes of a commit, to choose a part of them.
    Parts(Box<crate::commit_select::CommitSelection>),
    /// The changes git's `stage`, `unstage` or `discard` chooses among.
    Selection(crate::git_select::Selection),
}

impl Listing {
    /// The changes of a commit to choose among; none for another form's listing.
    #[must_use]
    pub fn parts(self) -> Option<crate::commit_select::CommitSelection> {
        match self {
            Self::Parts(listed) => Some(*listed),
            _ => None,
        }
    }

    /// The stack window's listing; none for another form's.
    #[must_use]
    pub fn stack(self) -> Option<Stacked> {
        match self {
            Self::Stack(listed) => Some(listed),
            _ => None,
        }
    }

    /// The absorb window's listing; none for another form's.
    #[must_use]
    pub fn absorb(self) -> Option<Absorbed> {
        match self {
            Self::Absorb(listed) => Some(listed),
            _ => None,
        }
    }

    /// The split window's listing; none for another form's.
    #[must_use]
    pub fn split(self) -> Option<Split> {
        match self {
            Self::Split(listed) => Some(listed),
            _ => None,
        }
    }

    /// The changes a git selection chooses among; none for another form's.
    #[must_use]
    pub fn selection(self) -> Option<crate::git_select::Selection> {
        match self {
            Self::Selection(listed) => Some(listed),
            _ => None,
        }
    }

    /// The history window's listing; none for another form's.
    #[must_use]
    pub fn history(self) -> Option<FileHistory> {
        match self {
            Self::History(listed) => Some(listed),
            _ => None,
        }
    }

    /// The evolog window's listing; none for another form's.
    #[must_use]
    pub fn evolog(self) -> Option<Evolog> {
        match self {
            Self::Evolog(listed) => Some(listed),
            _ => None,
        }
    }

    /// The converge window's listing; none for another form's.
    #[must_use]
    pub fn converge(self) -> Option<Divergences> {
        match self {
            Self::Converge(listed) => Some(listed),
            _ => None,
        }
    }

    /// The diff window's file of `diff PATH --since`; none for another form's.
    #[must_use]
    pub fn interdiff_file(self) -> Option<crate::native::InterdiffFile> {
        match self {
            Self::InterdiffFile(file) => Some(file),
            _ => None,
        }
    }

    /// The directory window's listing of `diff --since`; none for another form's.
    #[must_use]
    pub fn interdiff(self) -> Option<crate::native::InterdiffListing> {
        match self {
            Self::Interdiff(listed) => Some(listed),
            _ => None,
        }
    }
}

/// The jj repository holding `cwd`, reading the user's jj config as `discovery` says.
/// `command` names the command in the refusal outside jj.
///
/// # Errors
///
/// [`ResolveError::NeedsJj`] in a git repository, and [`ResolveError::Vcs`] outside any
/// repository or when jj-lib cannot load it.
pub fn open(
    cwd: &Path,
    discovery: &Discovery,
    command: &'static str,
) -> Result<JjRepository, ResolveError> {
    jj_at(cwd, discovery)?.ok_or(ResolveError::NeedsJj(command))
}

/// The jj repository holding `cwd`, reading the user's jj config as `discovery` says; none
/// for a git repository.
///
/// # Errors
///
/// [`VcsError::NotARepository`] outside any repository, and the errors of jj-lib's load.
pub(crate) fn jj_at(cwd: &Path, discovery: &Discovery) -> Result<Option<JjRepository>, VcsError> {
    let found = crate::native::find_from(cwd).ok_or_else(|| {
        VcsError::NotARepository(Utf8PathBuf::from(cwd.to_string_lossy().into_owned()))
    })?;
    if found.kind != RepoKind::Jj {
        return Ok(None);
    }
    let root = Utf8PathBuf::from_path_buf(found.root).map_err(VcsError::NotUtf8)?;
    Ok(Some(JjRepository::discover_with(&root, discovery.jj_access())?))
}

/// The conflicted commits `revset` names in the jj repository holding `cwd`, children first
/// (`stack`); without a revset, the mutable ones.
///
/// # Errors
///
/// As [`open`], and [`ResolveError::Vcs`] when the revset does not resolve.
pub fn stack(
    cwd: &Path,
    revset: Option<&str>,
    discovery: &Discovery,
) -> Result<Vec<StackCommit>, ResolveError> {
    Ok(stacked(cwd, revset, discovery)?.commits)
}

/// [`stack`]'s commits, and the root of the repository their paths are relative to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stacked {
    pub root: Utf8PathBuf,
    pub commits: Vec<StackCommit>,
}

/// As [`stack`], with the repository's root (the stack window).
///
/// # Errors
///
/// As [`stack`].
pub fn stacked(
    cwd: &Path,
    revset: Option<&str>,
    discovery: &Discovery,
) -> Result<Stacked, ResolveError> {
    let mut repo = open(cwd, discovery, "stack")?;
    let commits = repo.stack(revset)?;
    Ok(Stacked { root: repo.root().to_owned(), commits })
}

/// The versions of `path`, relative to `cwd`, in the working-copy commit across the
/// operation log of the jj repository holding `cwd`, newest first, at most `limit` of them
/// (`history`).
///
/// # Errors
///
/// As [`open`]; [`ResolveError::Vcs`] for a path outside the repository, and as
/// [`JjRepository::history`] fails.
pub fn history(
    cwd: &Path,
    path: &Path,
    limit: Option<usize>,
    discovery: &Discovery,
) -> Result<(Utf8PathBuf, Vec<FileVersion>), ResolveError> {
    let FileHistory { path, versions, .. } = file_history(cwd, path, limit, discovery)?;
    Ok((path, versions))
}

/// [`history`]'s versions, with the repository's root and the path relative to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHistory {
    pub root: Utf8PathBuf,
    pub path: Utf8PathBuf,
    pub versions: Vec<FileVersion>,
}

/// As [`history`], with the repository's root (the history window).
///
/// # Errors
///
/// As [`history`].
pub fn file_history(
    cwd: &Path,
    path: &Path,
    limit: Option<usize>,
    discovery: &Discovery,
) -> Result<FileHistory, ResolveError> {
    let mut repo = open(cwd, discovery, "history")?;
    let file = crate::resolve::absolute(&cwd.join(path))?;
    let relative = file
        .strip_prefix(repo.root())
        .map_err(|_| VcsError::OutsideRepository(file.clone()))?
        .to_owned();
    let versions = repo.history(&relative, limit)?;
    Ok(FileHistory { root: repo.root().to_owned(), path: relative, versions })
}

/// The hunks of the working-copy commit of the jj repository holding `cwd`, under `paths`
/// relative to `cwd`, each with the commit it goes into among `request.into`; with
/// `request.apply`, moved there and into the new commits `request.commits` describes, at the
/// operation `request.listed_at` names when given (`absorb`). `request.paths` is ignored:
/// `paths` takes its place.
///
/// # Errors
///
/// As [`open`]; [`ResolveError::Vcs`] for a path outside the repository and as
/// [`JjRepository::absorb`] fails.
pub fn absorb(
    cwd: &Path,
    paths: &[std::path::PathBuf],
    request: &AbsorbRequest<'_>,
    discovery: &Discovery,
) -> Result<Absorbed, ResolveError> {
    let mut repo = open(cwd, discovery, "absorb")?;
    let relative = relative_to(repo.root(), cwd, paths)?;
    Ok(repo.absorb(&AbsorbRequest { paths: &relative, ..*request })?)
}

/// The changes of the working copy of the repository holding `cwd`, under `paths` relative
/// to `cwd`, listed and with `request.apply` written into new commits (spec §7.5.6): in jj,
/// those of `@` or of `request.rev`; in git, those of the files on disk against `HEAD`.
/// `request.paths` is ignored: `paths` takes its place.
///
/// # Errors
///
/// [`ResolveError::NeedsJj`] for `request.rev` or [`Placement::Parallel`] in a git
/// repository; [`ResolveError::Vcs`] outside any repository, for a path outside it, and as
/// [`JjRepository::split`] or [`GitRepository::split`] fails.
pub fn split(
    cwd: &Path,
    paths: &[std::path::PathBuf],
    request: &SplitRequest<'_>,
    discovery: &Discovery,
) -> Result<Split, ResolveError> {
    if let Some(mut repo) = jj_at(cwd, discovery)? {
        let relative = relative_to(repo.root(), cwd, paths)?;
        return Ok(repo.split(&SplitRequest { paths: &relative, ..*request })?);
    }
    if request.rev.is_some() {
        return Err(ResolveError::NeedsJj("split -r"));
    }
    if request.placement == Placement::Parallel {
        return Err(ResolveError::NeedsJj("split --parallel"));
    }
    let found = crate::native::find_from(cwd).ok_or_else(|| {
        VcsError::NotARepository(Utf8PathBuf::from(cwd.to_string_lossy().into_owned()))
    })?;
    let root = Utf8PathBuf::from_path_buf(found.root).map_err(VcsError::NotUtf8)?;
    let mut repo = GitRepository::open(&root)?
        .with_limit(discovery.limit())
        .with_write_queue(discovery.write_queue());
    let relative = relative_to(&root, cwd, paths)?;
    Ok(repo.split(&SplitRequest { paths: &relative, ..*request })?)
}

/// Each of `paths`, relative to `cwd`, relative to `root`.
pub(crate) fn relative_to(
    root: &Utf8Path,
    cwd: &Path,
    paths: &[std::path::PathBuf],
) -> Result<Vec<Utf8PathBuf>, VcsError> {
    paths
        .iter()
        .map(|path| {
            let file = crate::resolve::absolute(&cwd.join(path))?;
            file.strip_prefix(root)
                .map(Utf8Path::to_owned)
                .map_err(|_| VcsError::OutsideRepository(file.clone()))
        })
        .collect()
}

/// Undo the absorb applied at operation `applied_at` in the jj repository holding `cwd`.
///
/// # Errors
///
/// As [`open`]; and [`ResolveError::Vcs`] as [`JjRepository::undo_absorb`] fails.
pub fn undo_absorb(
    cwd: &Path,
    applied_at: &str,
    discovery: &Discovery,
) -> Result<Undone, ResolveError> {
    Ok(open(cwd, discovery, "absorb")?.undo_absorb(applied_at)?)
}

/// Undo the split written at operation `applied_at` in the jj repository holding `cwd`
/// (spec §7.5.6).
///
/// # Errors
///
/// As [`open`]; and [`ResolveError::Vcs`] as [`JjRepository::undo_split`] fails.
pub fn undo_split(
    cwd: &Path,
    applied_at: &str,
    discovery: &Discovery,
) -> Result<Undone, ResolveError> {
    Ok(open(cwd, discovery, "split")?.undo_split(applied_at)?)
}

/// What `absorb`'s listing says after a hunk that stays in the working copy, and why
/// (spec §7.5.3).
#[must_use]
pub fn stays(stay: &Stay) -> String {
    match stay {
        Stay::NoCommit => "stays: no one commit in --into wrote its lines".to_owned(),
        Stay::WouldConflict(change) => {
            format!("stays: would conflict in {}", change.id(vcs::IdKind::Change))
        }
        Stay::Kept => "stays: kept".to_owned(),
        Stay::WholePath => "stays: a whole path goes only where you send it".to_owned(),
    }
}

/// The versions of the change in the one commit `rev` names, default `@`, in the jj
/// repository holding `cwd`, newest first, at most `limit` of them (`evolog`).
///
/// # Errors
///
/// As [`open`], and as [`JjRepository::evolog`] fails.
pub fn evolog(
    cwd: &Path,
    rev: Option<&str>,
    limit: Option<usize>,
    discovery: &Discovery,
) -> Result<Evolog, ResolveError> {
    let mut repo = open(cwd, discovery, "evolog")?;
    Ok(repo.evolog(rev.unwrap_or(WORKING_COPY), limit)?)
}

/// The divergent changes that `revsets` name in the jj repository holding `cwd`; without a
/// revset, those of jj's `revsets.converge` (`converge`).
///
/// # Errors
///
/// As [`open`], and [`ResolveError::Vcs`] as [`JjRepository::divergences`] fails.
pub fn divergences(
    cwd: &Path,
    revsets: &[String],
    discovery: &Discovery,
) -> Result<Divergences, ResolveError> {
    Ok(open(cwd, discovery, CONVERGE)?.divergences(revsets)?)
}

/// The one divergent change and the copies that the proposal `request` chooses, in the jj
/// repository holding `cwd` (`converge --review`).
///
/// # Errors
///
/// As [`open`], and [`ResolveError::Vcs`] as [`JjRepository::converge_proposal`] fails.
pub fn converge_proposal(
    cwd: &Path,
    request: &ProposalRequest<'_>,
    discovery: &Discovery,
) -> Result<ConvergeProposal, ResolveError> {
    Ok(open(cwd, discovery, CONVERGE)?.converge_proposal(request)?)
}

/// Converge the one divergent change of `request` in the jj repository holding `cwd`
/// (`converge --headless`).
///
/// # Errors
///
/// As [`open`], and [`ResolveError::Vcs`] as [`JjRepository::converge`] fails.
pub fn converge(
    cwd: &Path,
    request: &ConvergeRequest<'_>,
    discovery: &Discovery,
) -> Result<ConvergeOutcome, ResolveError> {
    Ok(open(cwd, discovery, CONVERGE)?.converge(request)?)
}

/// Converge each change of `request` in one operation, in the jj repository holding `cwd`.
///
/// # Errors
///
/// As [`open`], and [`ResolveError::Vcs`] as [`JjRepository::converge_all`] fails.
pub fn converge_all(
    cwd: &Path,
    request: &ConvergeAllRequest<'_>,
    discovery: &Discovery,
) -> Result<Option<ConvergedAll>, ResolveError> {
    Ok(open(cwd, discovery, CONVERGE)?.converge_all(request)?)
}

const CONVERGE: &str = "converge";

/// `message` as jj stores the description a user gives: with one line end, or empty.
#[must_use]
pub fn described(message: &str) -> std::borrow::Cow<'_, str> {
    if message.is_empty() || message.ends_with('\n') {
        message.into()
    } else {
        format!("{message}\n").into()
    }
}

/// An earlier resolution of a conflict (spec §7.5.5): an earlier version of it, the file
/// the version that resolved it held, and that version.
#[derive(Debug, Clone)]
pub struct EarlierResolution {
    pub conflict: merge_core::merge3::Inputs,
    pub resolved: merge_core::text::Text,
    pub version: ChangeVersion,
}

/// A jj conflict whose earlier resolutions a merge looks for (spec §7.5.5): the commit it
/// was read from, or none for the working-copy commit, and its path.
#[derive(Debug, Clone)]
pub struct EarlierSource {
    pub(crate) root: Utf8PathBuf,
    pub(crate) path: Utf8PathBuf,
    pub(crate) commit: Option<vcs::CommitId>,
    pub(crate) discovery: Discovery,
}

impl EarlierSource {
    /// The conflict's earlier resolutions, newest first, as [`earlier_resolutions`] finds
    /// them. Reads only: no snapshot.
    ///
    /// # Errors
    ///
    /// As [`earlier_resolutions`], and [`vcs::VcsError::NoWorkingCopy`] when the workspace
    /// has no working copy.
    pub fn find(&self) -> Result<Vec<EarlierResolution>, ResolveError> {
        let repo = open(self.root.as_std_path(), &self.discovery, "resolve")?;
        let id = match &self.commit {
            Some(id) => id.clone(),
            None => repo
                .working_copy_id()?
                .ok_or_else(|| VcsError::NoWorkingCopy(repo.root().to_owned()))?,
        };
        Ok(decoded(&self.path, repo.earlier_resolutions(&id, &self.path)?, self.discovery.limit()))
    }
}

/// The earlier resolutions of the conflict at `path`, relative to the root, in the evolog of
/// the commit `id` in the jj repository at `root`, newest first. A version whose conflict or
/// file does not decode as text is logged and left out: it only loses an offer.
///
/// # Errors
///
/// As [`open`], and as [`JjRepository::earlier_resolutions`] fails.
pub fn earlier_resolutions(
    root: &Utf8Path,
    id: &vcs::CommitId,
    path: &Utf8Path,
    discovery: &Discovery,
) -> Result<Vec<EarlierResolution>, ResolveError> {
    let repo = open(root.as_std_path(), discovery, "resolve")?;
    Ok(decoded(path, repo.earlier_resolutions(id, path)?, discovery.limit()))
}

/// `pairs` decoded as text; a pair that does not decode is logged and left out.
fn decoded(
    path: &Utf8Path,
    pairs: Vec<vcs_jj::ResolvedPair>,
    limit: merge_content::ByteLimit,
) -> Vec<EarlierResolution> {
    pairs
        .into_iter()
        .filter_map(|pair| {
            let decoded =
                crate::resolve::parent_inputs(path, pair.conflict, limit).and_then(|conflict| {
                    crate::decode_text(pair.resolved, limit)
                        .map(|resolved| (conflict, resolved))
                        .map_err(|source| ResolveError::NotText {
                            path: path.to_owned(),
                            term: format!("the file at {}", pair.version.commit),
                            source,
                        })
                });
            match decoded {
                Ok((conflict, resolved)) => {
                    Some(EarlierResolution { conflict, resolved, version: pair.version })
                }
                Err(error) => {
                    tracing::warn!(%error, %path, "an earlier resolution does not load");
                    None
                }
            }
        })
        .collect()
}

/// The revision `evolog` and `diff --since` read without `-r`.
pub const WORKING_COPY: &str = "@";

#[cfg(test)]
mod tests {
    use vcs::ChangeInfo;

    use super::*;

    #[test]
    fn a_hunk_that_stays_says_why() {
        let change = ChangeInfo {
            commit: "c-kkkk".to_owned(),
            change_id: Some("kkkk".to_owned()),
            full: vcs::FullIds::default(),
            summary: None,
            unique: vcs::UniquePrefixes::default(),
        };
        assert_eq!(stays(&Stay::NoCommit), "stays: no one commit in --into wrote its lines");
        assert_eq!(stays(&Stay::WouldConflict(change)), "stays: would conflict in kkkk");
        assert_eq!(stays(&Stay::Kept), "stays: kept");
    }
}
