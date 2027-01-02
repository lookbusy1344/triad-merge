//! What a host asks for: one window of triad, on files or on a repository.

use std::path::PathBuf;

use merge_config::settings::Settings;
use merge_core::document::{Labels, MergeOptions};
use merge_session::invocation::{
    Absorb, Converge, Diff, DiffFlags, Merge, MergeFiles, Resolve, SelectParts, SemanticsFlags,
    Split, Stack, Window,
};

/// A window to open. Each path of a file is absolute. A path in a repository can also be
/// relative to the directory that the request names.
#[derive(Debug, Clone)]
pub struct Request {
    /// The directory in the repository; none for a request on files.
    pub(crate) dir: Option<PathBuf>,
    form: Form,
    title: Option<String>,
    headings: Option<[String; 2]>,
    read_only: bool,
    ignores_immutable: bool,
}

#[derive(Debug, Clone)]
enum Form {
    Merge { files: MergeFiles, output: PathBuf },
    Diff { left: PathBuf, right: PathBuf },
    Changes { rev: Option<String> },
    DiffFile { path: PathBuf, rev: Option<String> },
    Resolve { path: Option<PathBuf>, rev: Option<String> },
    Stack { revset: Option<String> },
    Split { rev: Option<String> },
    Absorb { from: Option<String>, into: Option<String> },
    Converge { revset: Option<String> },
    Select(SelectParts),
}

impl Request {
    fn on_files(form: Form) -> Self {
        Self {
            dir: None,
            form,
            title: None,
            headings: None,
            read_only: false,
            ignores_immutable: false,
        }
    }

    fn in_repository(dir: impl Into<PathBuf>, form: Form) -> Self {
        Self {
            dir: Some(dir.into()),
            form,
            title: None,
            headings: None,
            read_only: false,
            ignores_immutable: false,
        }
    }

    /// The merge of `left` and `right`, which come from `base`. A save writes `output`.
    #[must_use]
    pub fn merge(
        base: impl Into<PathBuf>,
        left: impl Into<PathBuf>,
        right: impl Into<PathBuf>,
        output: impl Into<PathBuf>,
    ) -> Self {
        let files = MergeFiles { base: base.into(), left: left.into(), right: right.into() };
        Self::on_files(Form::Merge { files, output: output.into() })
    }

    /// The differences between two files or two directories.
    #[must_use]
    pub fn diff(left: impl Into<PathBuf>, right: impl Into<PathBuf>) -> Self {
        Self::on_files(Form::Diff { left: left.into(), right: right.into() })
    }

    /// The files of the working copy that differ from `rev`, in the repository that holds
    /// `dir`. Without `rev`, from the parent of the working copy.
    #[must_use]
    pub fn changes(dir: impl Into<PathBuf>, rev: Option<String>) -> Self {
        Self::in_repository(dir, Form::Changes { rev })
    }

    /// The file `path` of the working copy against `rev`. Without `rev`, against the parent of
    /// the working copy.
    #[must_use]
    pub fn diff_file(
        dir: impl Into<PathBuf>,
        path: impl Into<PathBuf>,
        rev: Option<String>,
    ) -> Self {
        Self::in_repository(dir, Form::DiffFile { path: path.into(), rev })
    }

    /// Each conflicted file of the working copy, one window after the other.
    #[must_use]
    pub fn resolve(dir: impl Into<PathBuf>) -> Self {
        Self::in_repository(dir, Form::Resolve { path: None, rev: None })
    }

    /// The conflict at `path`, in the jj commit `rev` or without it in the working copy.
    #[must_use]
    pub fn resolve_file(
        dir: impl Into<PathBuf>,
        path: impl Into<PathBuf>,
        rev: Option<String>,
    ) -> Self {
        Self::in_repository(dir, Form::Resolve { path: Some(path.into()), rev })
    }

    /// The conflicted jj commits in `revset`. Without it, in `conflicts() & mutable()`.
    #[must_use]
    pub fn stack(dir: impl Into<PathBuf>, revset: Option<String>) -> Self {
        Self::in_repository(dir, Form::Stack { revset })
    }

    /// The split of the jj commit `rev` into more commits. Without `rev`, of `@`.
    #[must_use]
    pub fn split(dir: impl Into<PathBuf>, rev: Option<String>) -> Self {
        Self::in_repository(dir, Form::Split { rev })
    }

    /// The move of the changes in the jj commit `from` into its ancestors in the revset `into`.
    /// Without `from`, of those in `@`. Without `into`, into those in `mutable()`.
    #[must_use]
    pub fn absorb(dir: impl Into<PathBuf>, from: Option<String>, into: Option<String>) -> Self {
        Self::in_repository(dir, Form::Absorb { from, into })
    }

    /// The divergent jj changes in `revset`, each with the one commit that replaces its copies.
    /// Without it, those in `mutable()`.
    #[must_use]
    pub fn converge(dir: impl Into<PathBuf>, revset: Option<String>) -> Self {
        Self::in_repository(dir, Form::Converge { revset })
    }

    /// The changes of the jj commit `from` at or below `paths`, or all its changes without
    /// paths. The user selects the lines that go to the commit `into`, as with
    /// `jj squash --from --into -i`.
    #[must_use]
    pub fn move_changes(
        dir: impl Into<PathBuf>,
        from: impl Into<String>,
        into: impl Into<String>,
        paths: Vec<PathBuf>,
    ) -> Self {
        let select = SelectParts { from: from.into(), into: Some(into.into()), paths };
        Self::in_repository(dir, Form::Select(select))
    }

    /// The changes of the jj commit `from` at or below `paths`, or all its changes without
    /// paths. The lines that the user drops get the content of the parents again, as with
    /// `jj restore -i`.
    #[must_use]
    pub fn restore_changes(
        dir: impl Into<PathBuf>,
        from: impl Into<String>,
        paths: Vec<PathBuf>,
    ) -> Self {
        let select = SelectParts { from: from.into(), into: None, paths };
        Self::in_repository(dir, Form::Select(select))
    }

    /// The title of a merge or diff window, in place of the names of its files.
    #[must_use]
    pub fn title(self, title: impl Into<String>) -> Self {
        Self { title: Some(title.into()), ..self }
    }

    /// The names of the two sides in the headings, left then right, in place of the revision and
    /// the path on disk. A copied patch names the file on the two sides. For
    /// [`Self::diff_file`]. It has no effect on the other requests.
    #[must_use]
    pub fn headings(self, headings: [String; 2]) -> Self {
        Self { headings: Some(headings), ..self }
    }

    /// A diff that changes no file: no pane takes an edit, and a conflict has no Resolve. For
    /// [`Self::diff`], [`Self::changes`] and [`Self::diff_file`]. The windows of the other
    /// requests write, so with this option they do not open.
    #[must_use]
    pub fn read_only(self) -> Self {
        Self { read_only: true, ..self }
    }

    /// The window can change immutable jj commits, as a command with `--ignore-immutable` does. The
    /// root commit never changes. For [`Self::split`], [`Self::absorb`], [`Self::move_changes`]
    /// and [`Self::restore_changes`]. The option has no effect on the other requests. The window
    /// does not ask about this, so the host asks the user first.
    #[must_use]
    pub fn ignore_immutable(self) -> Self {
        Self { ignores_immutable: true, ..self }
    }

    /// Whether the window can change immutable commits.
    pub(crate) fn ignores_immutable(&self) -> bool {
        self.ignores_immutable
            && matches!(self.form, Form::Split { .. } | Form::Absorb { .. } | Form::Select(_))
    }

    /// Whether [`Self::read_only`] is set for a window that writes.
    pub(crate) fn refuses_read_only(&self) -> bool {
        self.read_only
            && match self.form {
                Form::Diff { .. } | Form::Changes { .. } | Form::DiffFile { .. } => false,
                Form::Merge { .. }
                | Form::Resolve { .. }
                | Form::Stack { .. }
                | Form::Split { .. }
                | Form::Absorb { .. }
                | Form::Converge { .. }
                | Form::Select(_) => true,
            }
    }

    /// The form of this request, with the options of `settings`.
    pub(crate) fn window(self, settings: &Settings) -> Window {
        let Self { dir, form, title, headings, read_only, ignores_immutable: _ } = self;
        let options = || DiffFlags::default().merge_options(settings, &MergeOptions::default());
        match form {
            Form::Merge { files, output } => Window::Merge(Merge {
                files,
                output,
                options: options(),
                flags: DiffFlags::default(),
                semantics: SemanticsFlags::default(),
                labels: Labels::none(),
                title,
                commands: None,
                listed_at: None,
            }),
            Form::Diff { left, right } => Window::Diff(Diff {
                left,
                right,
                diff: settings.two_way(),
                title,
                readonly_left: read_only,
                readonly_right: read_only,
            }),
            Form::Changes { rev } => {
                Window::DiffChanges { rev, diff: settings.two_way(), title, read_only }
            }
            Form::DiffFile { path, rev } => Window::DiffNative {
                path: dir.map_or_else(|| path.clone(), |dir| dir.join(&path)),
                rev,
                op: None,
                last_change: false,
                diff: settings.two_way(),
                title,
                headings,
                read_only,
            },
            Form::Resolve { path, rev } => Window::Resolve(Resolve {
                path,
                target: None,
                commands: None,
                listed_at: None,
                options: options(),
                flags: DiffFlags::default(),
                semantics: SemanticsFlags::default(),
                rev,
                dry_run: false,
                reuse: false,
            }),
            Form::Stack { revset } => Window::Stack(Stack { revset, options: options() }),
            Form::Split { rev } => Window::Split(Split { rev, paths: Vec::new(), review: None }),
            Form::Absorb { from, into } => {
                Window::Absorb(Absorb { paths: Vec::new(), into, from, review: None })
            }
            Form::Select(select) => Window::SelectParts(select),
            Form::Converge { revset } => Window::Converge(Converge {
                revsets: revset.into_iter().collect(),
                options: options(),
                review: None,
            }),
        }
    }
}
