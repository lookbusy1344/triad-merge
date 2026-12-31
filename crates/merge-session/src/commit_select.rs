//! The changes of a jj commit, for a window that selects a part of them (spec §7.5.8). The
//! versions before and after the change are two trees in a temporary directory, as for
//! [`git_select`](crate::git_select).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use camino::{Utf8Path, Utf8PathBuf};
use vcs::{ChangeInfo, VcsError};
use vcs_git::select::{Pick, Skipped, Version};
use vcs_jj::{PartSkipped, Parts, PathVersion};

use crate::edit::{Bits, Chosen};
use crate::edit_tree::{Entry, Sink, Tree, TreeError};
use crate::git_select::{Left, Selection, copy_out, new_copies};
use crate::invocation::{Edit, SelectParts};
use crate::io::WriteError;
use crate::jj_native;
use crate::repo_path::relative_to;
use crate::repository::Discovery;

/// The name of the form in an error.
const COMMAND: &str = "a selection in a commit";

/// The changes of a commit to choose among.
#[derive(Debug)]
pub struct CommitSelection {
    pub selection: Selection,
    /// The commit with the changes.
    pub source: ChangeInfo,
    /// The commit that the kept changes go to. None: the dropped changes leave the source.
    pub destination: Option<ChangeInfo>,
}

/// The commits that a selection goes into.
#[derive(Debug)]
pub(crate) struct CommitSink {
    root: Utf8PathBuf,
    discovery: Discovery,
    parts: Parts,
}

/// Copy the versions that `select` chooses between in the jj repository that holds `cwd`.
/// [`Tree::write`] then writes the selection into the commits, in one operation.
///
/// # Errors
///
/// [`TreeError::NeedsJj`] in a git repository; [`TreeError::Vcs`] outside a repository, for a path
/// outside it, and as [`vcs_jj::JjRepository::parts`] fails; and [`TreeError::Write`] when a
/// version cannot be copied.
pub fn open(
    cwd: &Path,
    select: &SelectParts,
    discovery: &Discovery,
) -> Result<CommitSelection, TreeError> {
    let mut repo =
        jj_native::jj_at(cwd, discovery)?.ok_or(TreeError::NeedsJj { command: COMMAND })?;
    let root = vcs::Repository::root(&repo).to_owned();
    let within = relative_to(&root, cwd, &select.paths)?;
    let mut parts = repo.parts(&select.from, select.into.as_deref(), &within)?;
    let left = parts.skipped.iter().map(|(path, why)| Left { path: path.clone(), why: left(*why) });
    let left = left.collect();
    let (source, destination) = (parts.source.clone(), parts.destination.clone());

    let (copies, sides) = new_copies()?;
    let mut listed = Vec::new();
    // The copies hold the versions from now.
    for (path, versions) in std::mem::take(&mut parts.changes) {
        let versions = versions.map(version);
        let bits = Bits::Recorded(versions.each_ref().map(Version::executable));
        for (side, version) in sides.iter().zip(&versions) {
            let copy = side.join(&path);
            copy_out(version, bits, &copy).map_err(|source| WriteError { path: copy, source })?;
        }
        listed.push((PathBuf::from(path), bits));
    }
    let [before, after] = sides;
    let roots = Edit { left: before, right: after, output: root.clone().into(), title: None };
    let sink = Sink::Commit(Box::new(CommitSink { root, discovery: discovery.clone(), parts }));
    let tree = Tree::copied(roots, listed, sink, copies, discovery.limit())?;
    let selection = Selection { tree, left, proposed: BTreeMap::new() };
    Ok(CommitSelection { selection, source, destination })
}

fn version(version: PathVersion) -> Version {
    match version {
        PathVersion::Absent => Version::Absent,
        PathVersion::File { bytes, executable } => Version::File { bytes, executable },
        PathVersion::Link(target) => Version::Link(target.into()),
    }
}

fn left(why: PartSkipped) -> Skipped {
    match why {
        PartSkipped::Conflict => Skipped::Conflict,
        PartSkipped::Submodule => Skipped::Submodule,
        PartSkipped::TooLarge => Skipped::TooLarge,
    }
}

impl CommitSink {
    /// Write what is chosen for each entry.
    pub(crate) fn write<'a>(
        &self,
        chosen: impl Iterator<Item = (&'a Entry, &'a Chosen)>,
    ) -> Result<(), TreeError> {
        let chosen = chosen
            .map(|(entry, chosen)| Ok((entry.git_path()?.to_owned(), picked(entry, chosen)?)))
            .collect::<Result<Vec<_>, TreeError>>()?;
        let mut repo = jj_native::jj_at(self.root.as_std_path(), &self.discovery)?
            .ok_or(TreeError::NeedsJj { command: COMMAND })?;
        // The log of `vcs-jj` tells of a working copy that the write leaves stale.
        repo.write_parts(&self.parts, &chosen)?;
        Ok(())
    }
}

fn picked(entry: &Entry, chosen: &Chosen) -> Result<PathVersion, TreeError> {
    Ok(match entry.pick(chosen)? {
        Pick::Absent => PathVersion::Absent,
        Pick::File { bytes, side } => {
            PathVersion::File { bytes, executable: entry.executable(side) }
        }
        Pick::Link(target) => {
            let target = Utf8Path::from_path(&target).ok_or(VcsError::NotUtf8(target.clone()))?;
            PathVersion::Link(target.as_str().to_owned())
        }
    })
}
