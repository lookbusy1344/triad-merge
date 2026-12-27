//! The commit that last changed each line of a file (spec §7.3, `docs/DESIGN.md` §C4).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::convert::Infallible;
use std::hash::Hash;
use std::ops::Range;

use crate::ChangeInfo;

/// A moment as the VCS records it: seconds since the Unix epoch, and the recorder's offset
/// from UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timestamp {
    pub seconds: i64,
    pub offset_seconds: i32,
}

/// How a commit of a divergent change is told from the other commits of the change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divergence {
    /// The number that jj gives a visible commit: 0 in `CHANGE/0`.
    Copy(usize),
    /// jj hides the commit, so only its commit ID names it.
    Hidden,
}

/// The commit that last changed a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineOrigin {
    pub change: ChangeInfo,
    /// The whole description, as the VCS stores it.
    pub description: String,
    pub author: String,
    /// When the author made the change.
    pub time: Timestamp,
    /// Whether the commit is jj's working-copy commit, `@`. git's working tree is no commit.
    pub working_copy: bool,
    /// Set while two or more visible commits have the change ID. git has no change IDs.
    pub divergence: Option<Divergence>,
    /// Whether jj hides the commit, as after a rewrite. The change ID of a hidden commit names
    /// other commits, or none. git hides no commit.
    pub hidden: bool,
}

/// Lines `lines` of a file come from `origins[origin]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginRun {
    pub lines: Range<usize>,
    pub origin: usize,
}

/// The origins of one file's lines. Each commit appears once in `origins`, in the order its
/// first line appears. The runs lie in order without overlapping, and touching runs have
/// different origins. A line no run covers has no origin: a backend covers every line, and an
/// annotation carried onto edited text leaves the changed lines out, until
/// [`Annotation::filled`] gives them one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Annotation {
    pub origins: Vec<LineOrigin>,
    pub runs: Vec<OriginRun>,
}

impl Annotation {
    /// The annotation of runs of lines, each with the key of its commit, in order and
    /// covering the file. `origin` gives a commit's origin; it runs once per distinct key, in
    /// order of first appearance. Neighbouring runs with one key merge.
    ///
    /// # Errors
    ///
    /// The first error `origin` returns.
    pub fn from_runs<K: Eq + Hash, E>(
        runs: impl IntoIterator<Item = (Range<usize>, K)>,
        mut origin: impl FnMut(&K) -> Result<LineOrigin, E>,
    ) -> Result<Self, E> {
        let mut annotation = Self::default();
        let mut index: HashMap<K, usize> = HashMap::new();
        for (lines, key) in runs {
            let at = match index.entry(key) {
                Entry::Occupied(entry) => *entry.get(),
                Entry::Vacant(entry) => {
                    annotation.origins.push(origin(entry.key())?);
                    *entry.insert(annotation.origins.len() - 1)
                }
            };
            match annotation.runs.last_mut() {
                Some(last) if last.origin == at && last.lines.end == lines.start => {
                    last.lines.end = lines.end;
                }
                _ => annotation.runs.push(OriginRun { lines, origin: at }),
            }
        }
        Ok(annotation)
    }

    /// The annotation of a text of `lines` lines, with `origin` for each line that has none.
    #[must_use]
    pub fn filled(self, lines: usize, origin: &LineOrigin) -> Self {
        let commit = &origin.change.full.commit;
        let known = self.origins.iter().position(|held| held.change.full.commit == *commit);
        let fill = known.unwrap_or(self.origins.len());
        let mut runs = Vec::with_capacity(self.runs.len() * 2 + 1);
        let mut covered = 0;
        for run in self.runs {
            if covered < run.lines.start {
                runs.push((covered..run.lines.start, fill));
            }
            covered = run.lines.end;
            runs.push((run.lines, run.origin));
        }
        if covered < lines {
            runs.push((covered..lines, fill));
        }
        let Ok(filled) = Self::from_runs(runs, |&at| {
            Ok::<_, Infallible>(self.origins.get(at).unwrap_or(origin).clone())
        });
        filled
    }

    /// The origin of line `line`, or `None` past the last line.
    #[must_use]
    pub fn origin(&self, line: usize) -> Option<&LineOrigin> {
        self.origin_index(line).map(|index| &self.origins[index])
    }

    /// The index in `origins` of the origin of line `line`, or `None` past the last line.
    #[must_use]
    pub fn origin_index(&self, line: usize) -> Option<usize> {
        let run = self.runs.partition_point(|run| run.lines.end <= line);
        self.runs.get(run).filter(|run| run.lines.contains(&line)).map(|run| run.origin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(summary: &str) -> LineOrigin {
        LineOrigin {
            change: ChangeInfo {
                commit: format!("c-{summary}"),
                change_id: None,
                full: crate::FullIds { commit: format!("c-{summary}"), change: None },
                summary: Some(summary.to_owned()),
                unique: crate::UniquePrefixes::default(),
            },
            description: summary.to_owned(),
            author: "triad".to_owned(),
            time: Timestamp { seconds: 0, offset_seconds: 0 },
            working_copy: false,
            divergence: None,
            hidden: false,
        }
    }

    fn run(lines: Range<usize>, origin: usize) -> OriginRun {
        OriginRun { lines, origin }
    }

    fn build(runs: &[(Range<usize>, &'static str)]) -> (Annotation, Vec<&'static str>) {
        let mut asked = Vec::new();
        let annotation = Annotation::from_runs(runs.iter().cloned(), |key: &&str| {
            asked.push(*key);
            Ok::<_, ()>(origin(key))
        })
        .unwrap();
        (annotation, asked)
    }

    #[test]
    fn each_commit_is_looked_up_once_in_order_of_first_appearance() {
        let (annotation, asked) = build(&[(0..1, "b"), (1..3, "a"), (3..4, "b")]);
        assert_eq!(asked, ["b", "a"]);
        assert_eq!(annotation.origins, [origin("b"), origin("a")]);
        assert_eq!(annotation.runs, [run(0..1, 0), run(1..3, 1), run(3..4, 0)]);
    }

    #[test]
    fn neighbouring_runs_of_one_commit_merge() {
        let (annotation, _) = build(&[(0..1, "a"), (1..2, "a"), (2..5, "a"), (5..6, "b")]);
        assert_eq!(annotation.runs, [run(0..5, 0), run(5..6, 1)]);
    }

    #[test]
    fn no_runs_give_an_empty_annotation() {
        let (annotation, asked) = build(&[]);
        assert_eq!(annotation, Annotation::default());
        assert_eq!(asked, [""; 0]);
        assert_eq!(annotation.origin(0), None);
    }

    #[test]
    fn a_line_finds_its_runs_origin() {
        let (annotation, _) = build(&[(0..2, "a"), (2..3, "b"), (3..5, "a")]);
        let summary = |line| annotation.origin(line).and_then(|o| o.change.summary.as_deref());
        assert_eq!(
            (0..6).map(summary).collect::<Vec<_>>(),
            [Some("a"), Some("a"), Some("b"), Some("a"), Some("a"), None]
        );
    }

    #[test]
    fn filling_gives_the_lines_without_an_origin_the_one_given() {
        let gaps = Annotation {
            origins: vec![origin("a"), origin("b")],
            runs: vec![run(1..2, 0), run(4..5, 1)],
        };
        let filled = gaps.filled(7, &origin("at"));
        assert_eq!(filled.origins, [origin("at"), origin("a"), origin("b")]);
        assert_eq!(
            filled.runs,
            [run(0..1, 0), run(1..2, 1), run(2..4, 0), run(4..5, 2), run(5..7, 0)]
        );
    }

    #[test]
    fn filling_joins_the_runs_the_origin_already_has() {
        let (held, _) = build(&[(0..1, "a"), (1..2, "at")]);
        let filled = held.filled(4, &origin("at"));
        assert_eq!(filled.origins, [origin("a"), origin("at")]);
        assert_eq!(filled.runs, [run(0..1, 0), run(1..4, 1)]);
    }

    #[test]
    fn filling_leaves_a_covered_and_an_empty_text_as_they_are() {
        let (covered, _) = build(&[(0..2, "a")]);
        assert_eq!(covered.clone().filled(2, &origin("at")), covered);
        assert_eq!(Annotation::default().filled(0, &origin("at")), Annotation::default());
    }

    #[test]
    fn the_first_lookup_error_stops_the_build() {
        let mut asked = Vec::new();
        let result = Annotation::from_runs([(0..1, "a"), (1..2, "b"), (2..3, "c")], |key| {
            asked.push(*key);
            if *key == "b" { Err("no b") } else { Ok(origin(key)) }
        });
        assert_eq!(result, Err("no b"));
        assert_eq!(asked, ["a", "b"]);
    }
}
