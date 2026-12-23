//! Rename and copy detection by content, as jj's git backend finds them (spec §6.1): an added
//! file renames a deleted one, or copies a modified one.

use std::cmp::Ordering;

/// A deleted, modified or added file. It holds no bytes: [`renames`] and [`copies`] load them
/// only for a similarity pass, and only for files whose sizes allow a match.
#[derive(Debug, Clone, Copy)]
pub struct Candidate<'a, K> {
    /// The file's identity, which orders the search: git's blob ID in triad.
    pub id: K,
    /// The path, its components joined by `/`.
    pub location: &'a [u8],
    /// The length of its bytes.
    pub len: usize,
    /// It pairs only with a file of the same bytes, as a binary file does.
    pub exact_only: bool,
}

impl<'a, K> Candidate<'a, K> {
    /// The candidate for a file of `bytes`.
    #[must_use]
    pub fn of(id: K, location: &'a [u8], bytes: &[u8]) -> Self {
        Self { id, location, len: bytes.len(), exact_only: is_binary(bytes) }
    }
}

/// Which slice given to [`renames`] or [`copies`] a file to load is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Deleted,
    Modified,
    Added,
}

/// The deleted file `deleted` renamed to the added file `added`, as indices into the slices
/// given to [`renames`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rename {
    pub deleted: usize,
    pub added: usize,
}

/// The added file `added` copied from the modified file `modified`, as indices into the slices
/// given to [`copies`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Copied {
    pub modified: usize,
    pub added: usize,
}

/// The share of a source file's bytes an added file must keep to count as its rename or copy.
pub const SIMILARITY: f32 = 0.5;

/// Above this many source files times this many added files, squared, the search keeps to
/// exact matches.
pub const LIMIT: usize = 1000;

/// The renames among `deleted` and `added`. `load` reads the bytes of a file, by its group
/// and its index there. Each added file loads at most once. A deleted file's bytes stay for
/// a later comparison while `cache` has room for them, and only until it pairs or no later
/// added file can compare with it by size; past `cache` it loads again. `cache` bounds the
/// load count alone, never the pairs found.
///
/// # Errors
///
/// The first error `load` returns.
pub fn renames<K: Ord, B: AsRef<[u8]>, E>(
    deleted: &[Candidate<'_, K>],
    added: &[Candidate<'_, K>],
    cache: usize,
    load: impl FnMut(Group, usize) -> Result<B, E>,
) -> Result<Vec<Rename>, E> {
    renames_within(deleted, added, LIMIT, cache, load)
}

/// [`renames`] under the limit `limit`.
fn renames_within<K: Ord, B: AsRef<[u8]>, E>(
    deleted: &[Candidate<'_, K>],
    added: &[Candidate<'_, K>],
    limit: usize,
    cache: usize,
    load: impl FnMut(Group, usize) -> Result<B, E>,
) -> Result<Vec<Rename>, E> {
    let found = search(deleted, added, Source::Deleted, limit, cache, load)?;
    Ok(found.into_iter().map(|(deleted, added)| Rename { deleted, added }).collect())
}

/// The copies among `modified`, each holding its new bytes, and `added`, the added files no
/// rename took. One modified file can be the source of many copies. `load` reads the bytes
/// of a file, by its group and its index there. A modified file's bytes stay while `cache`
/// has room for them, and only until no later added file can compare with it by size, as in
/// [`renames`].
///
/// # Errors
///
/// The first error `load` returns.
pub fn copies<K: Ord, B: AsRef<[u8]>, E>(
    modified: &[Candidate<'_, K>],
    added: &[Candidate<'_, K>],
    cache: usize,
    load: impl FnMut(Group, usize) -> Result<B, E>,
) -> Result<Vec<Copied>, E> {
    copies_within(modified, added, LIMIT, cache, load)
}

/// [`copies`] under the limit `limit`.
fn copies_within<K: Ord, B: AsRef<[u8]>, E>(
    modified: &[Candidate<'_, K>],
    added: &[Candidate<'_, K>],
    limit: usize,
    cache: usize,
    load: impl FnMut(Group, usize) -> Result<B, E>,
) -> Result<Vec<Copied>, E> {
    let found = search(modified, added, Source::Modified, limit, cache, load)?;
    Ok(found.into_iter().map(|(modified, added)| Copied { modified, added }).collect())
}

/// The files a search draws its sources from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// Deleted files: each pairs once.
    Deleted,
    /// Modified files: each can be the source of many added files.
    Modified,
}

impl Source {
    fn group(self) -> Group {
        match self {
            Self::Deleted => Group::Deleted,
            Self::Modified => Group::Modified,
        }
    }

    /// Whether a source leaves the search once it pairs.
    fn pairs_once(self) -> bool {
        self == Self::Deleted
    }
}

/// The pairs `(source, added)` gix's rewrite tracker finds between `sources` and `added`: an
/// identity pass, then, within `limit`, a similarity pass. Each walks the added files in order
/// of identity, then location. The similarity pass keeps at most `cache` bytes of sources
/// for later comparisons, beside the added file and the source it compares.
fn search<K: Ord, B: AsRef<[u8]>, E>(
    sources: &[Candidate<'_, K>],
    added: &[Candidate<'_, K>],
    source: Source,
    limit: usize,
    cache: usize,
    mut load: impl FnMut(Group, usize) -> Result<B, E>,
) -> Result<Vec<(usize, usize)>, E> {
    let order = by_id_and_location(sources);
    let destinations = by_id_and_location(added);
    let mut taken = vec![false; sources.len()];
    let mut matched = vec![false; added.len()];
    let mut found = Vec::new();
    for &dest in &destinations {
        let file = &added[dest];
        if file.len == 0 {
            continue;
        }
        let first = order.partition_point(|&s| sources[s].id < file.id);
        let same_id = order[first..]
            .iter()
            .copied()
            .take_while(|&s| sources[s].id == file.id)
            .filter(|&s| !taken[s]);
        if let Some(from) = preferring_name(same_id, sources, file) {
            taken[from] = source.pairs_once();
            matched[dest] = true;
            found.push((from, dest));
        }
    }
    let open_sources = taken.iter().filter(|&&t| !t).count();
    let open_destinations = matched.iter().filter(|&&m| !m).count();
    if !exceeds(open_sources, open_destinations, limit) {
        let pass = Pass { sources, added, source, order: &order, destinations: &destinations };
        pass.similar(cache, &mut taken, &matched, &mut found, &mut load)?;
    }
    Ok(found)
}

/// What a similarity pass reads: the files and the orders it walks them in.
struct Pass<'p, 'a, K> {
    sources: &'p [Candidate<'a, K>],
    added: &'p [Candidate<'a, K>],
    source: Source,
    order: &'p [usize],
    destinations: &'p [usize],
}

impl<K> Pass<'_, '_, K> {
    /// Add to `found` the similar pairs among the files `taken` and `matched` leave open.
    fn similar<B: AsRef<[u8]>, E>(
        &self,
        cache: usize,
        taken: &mut [bool],
        matched: &[bool],
        found: &mut Vec<(usize, usize)>,
        load: &mut impl FnMut(Group, usize) -> Result<B, E>,
    ) -> Result<(), E> {
        let Self { sources, added, source, order, destinations } = *self;
        // Whether the added file `dest` takes part in the similarity pass, and whether source `s`
        // can reach the threshold against it by size.
        let compared = |dest: usize| {
            let file = &added[dest];
            !matched[dest] && file.len > 0 && !file.exact_only
        };
        let fits = |s: usize, dest: usize| {
            !sources[s].exact_only && sizes_allow(sources[s].len, added[dest].len)
        };
        // The position in `destinations` of the last added file each source can compare with. A
        // source's bytes go after that comparison, since no later one needs them, or earlier
        // when `cache` has no room for them.
        let mut last_use = vec![None; sources.len()];
        for (at, &dest) in destinations.iter().enumerate().filter(|&(_, &dest)| compared(dest)) {
            for (s, last) in last_use.iter_mut().enumerate() {
                if fits(s, dest) {
                    *last = Some(at);
                }
            }
        }
        let mut loaded: Vec<Option<B>> =
            std::iter::repeat_with(|| None).take(sources.len()).collect();
        let mut retained = 0;
        for (at, &dest) in destinations.iter().enumerate() {
            if !compared(dest) {
                continue;
            }
            let file = &added[dest];
            let open: Vec<usize> =
                order.iter().copied().filter(|&s| !taken[s] && fits(s, dest)).collect();
            if open.is_empty() {
                continue;
            }
            let new = load(Group::Added, dest)?;
            let mut best: Option<(usize, f32, bool)> = None;
            for from in open {
                let old = if let Some(bytes) = loaded[from].take() {
                    retained -= bytes.as_ref().len();
                    bytes
                } else {
                    load(source.group(), from)?
                };
                let score = similarity(old.as_ref(), new.as_ref());
                let kept = retained
                    .checked_add(old.as_ref().len())
                    .filter(|&kept| kept <= cache && last_use[from] != Some(at));
                if let Some(kept) = kept {
                    retained = kept;
                    loaded[from] = Some(old);
                }
                if score < SIMILARITY {
                    continue;
                }
                let same_name = file_name(sources[from].location) == file_name(file.location);
                let better = best.is_none_or(|(_, best_score, best_same_name)| {
                    match score.total_cmp(&best_score) {
                        Ordering::Greater => true,
                        Ordering::Equal => same_name && !best_same_name,
                        Ordering::Less => false,
                    }
                });
                if better {
                    best = Some((from, score, same_name));
                }
            }
            if let Some((from, ..)) = best {
                if source.pairs_once() {
                    taken[from] = true;
                    if let Some(bytes) = loaded[from].take() {
                        retained -= bytes.as_ref().len();
                    }
                }
                found.push((from, dest));
            }
        }
        Ok(())
    }
}

/// The indices of `files` ordered by identity, then by location.
fn by_id_and_location<K: Ord>(files: &[Candidate<'_, K>]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by(|&a, &b| {
        files[a].id.cmp(&files[b].id).then_with(|| files[a].location.cmp(files[b].location))
    });
    order
}

/// The first of `matches`, indices into `sources`, whose file name is `dest`'s, else the first.
fn preferring_name<K>(
    mut matches: impl Iterator<Item = usize>,
    sources: &[Candidate<'_, K>],
    dest: &Candidate<'_, K>,
) -> Option<usize> {
    let first = matches.next()?;
    let name = file_name(dest.location);
    if file_name(sources[first].location) == name {
        return Some(first);
    }
    Some(matches.find(|&s| file_name(sources[s].location) == name).unwrap_or(first))
}

fn exceeds(sources: usize, destinations: usize, limit: usize) -> bool {
    let limit = u128::try_from(limit).unwrap_or(u128::MAX);
    let product = u128::try_from(sources).unwrap_or(u128::MAX)
        * u128::try_from(destinations).unwrap_or(u128::MAX);
    product > limit.saturating_mul(limit)
}

/// The last component of `location`.
fn file_name(location: &[u8]) -> &[u8] {
    location.rsplit(|&byte| byte == b'/').next().unwrap_or(location)
}

/// Whether `bytes` hold a NUL byte within git's sniff length, as gix tells binary files.
#[must_use]
pub fn is_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(crate::text::BINARY_SNIFF_BYTES).any(|&byte| byte == 0)
}

/// Whether files of `old` and `new` bytes can reach [`SIMILARITY`]. The bytes kept are at
/// most the smaller length, so [`similarity`] is at most this ratio, in the same arithmetic.
#[expect(
    clippy::cast_precision_loss,
    reason = "the same f32 arithmetic as `similarity`, so the bound holds as it rounds"
)]
fn sizes_allow(old: usize, new: usize) -> bool {
    old.min(new) as f32 / old.max(new) as f32 >= SIMILARITY
}

/// The share of `old`'s bytes that `new` keeps, over the larger of the two lengths: a
/// histogram line diff, each line with its terminator. An empty file keeps nothing.
#[expect(
    clippy::cast_precision_loss,
    reason = "the score follows gix's f32 arithmetic, so a score at the threshold falls as jj's does"
)]
fn similarity(old: &[u8], new: &[u8]) -> f32 {
    if old.is_empty() || new.is_empty() {
        return 0.0;
    }
    let input = imara_diff::InternedInput::new(
        imara_diff::sources::byte_lines(old),
        imara_diff::sources::byte_lines(new),
    );
    let diff = imara_diff::Diff::compute(imara_diff::Algorithm::Histogram, &input);
    let removed: usize = diff
        .hunks()
        .flat_map(|hunk| hunk.before)
        .map(|token| input.interner[input.before[token as usize]].len())
        .sum();
    (old.len() - removed) as f32 / old.len().max(new.len()) as f32
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use super::*;

    /// A cache that holds every source.
    const UNBOUNDED: usize = usize::MAX;

    /// A test file: its ID, path and bytes.
    #[derive(Clone, Copy)]
    struct File<'a> {
        id: u32,
        location: &'a str,
        bytes: &'a str,
    }

    fn file<'a>(id: u32, location: &'a str, bytes: &'a str) -> File<'a> {
        File { id, location, bytes }
    }

    fn candidates<'a>(files: &[File<'a>]) -> Vec<Candidate<'a, u32>> {
        files
            .iter()
            .map(|f| Candidate::of(f.id, f.location.as_bytes(), f.bytes.as_bytes()))
            .collect()
    }

    /// Renames as `(deleted, added)` pairs, and loads as `(group, index)`.
    type Run = (Vec<(usize, usize)>, Vec<(Group, usize)>);

    /// The renames under `limit`, as sorted pairs, and each load in the order made.
    fn run(deleted: &[File<'_>], added: &[File<'_>], limit: usize) -> Run {
        let loads = RefCell::new(Vec::new());
        let load = |group, ix: usize| -> Result<Vec<u8>, ()> {
            loads.borrow_mut().push((group, ix));
            let files = match group {
                Group::Deleted => deleted,
                Group::Added => added,
                Group::Modified => panic!("a rename search loads no modified file"),
            };
            Ok(files[ix].bytes.as_bytes().to_vec())
        };
        let found =
            renames_within(&candidates(deleted), &candidates(added), limit, UNBOUNDED, load)
                .expect("the loads succeed");
        let mut pairs: Vec<_> = found.into_iter().map(|r| (r.deleted, r.added)).collect();
        pairs.sort_unstable();
        (pairs, loads.into_inner())
    }

    fn pairs(deleted: &[File<'_>], added: &[File<'_>]) -> Vec<(usize, usize)> {
        run(deleted, added, LIMIT).0
    }

    fn loads(deleted: &[File<'_>], added: &[File<'_>]) -> Vec<(Group, usize)> {
        run(deleted, added, LIMIT).1
    }

    #[test]
    fn identical_bytes_are_a_rename() {
        assert_eq!(pairs(&[file(1, "a.txt", "x\n")], &[file(1, "b/c.txt", "x\n")]), [(0, 0)]);
    }

    #[test]
    fn a_file_keeping_three_quarters_of_its_bytes_is_a_rename() {
        // "4\n" goes: 6 of 8 bytes stay.
        let deleted = [file(1, "a", "1\n2\n3\n4\n")];
        assert_eq!(pairs(&deleted, &[file(2, "b", "1\n2\n3\n5\n")]), [(0, 0)]);
    }

    #[test]
    fn half_the_bytes_kept_is_a_rename_and_less_is_not() {
        // "cd\n" goes: 3 of 6 bytes stay, exactly the threshold.
        assert_eq!(pairs(&[file(1, "a", "ab\ncd\n")], &[file(2, "b", "ab\nxy\n")]), [(0, 0)]);
        // "2\n3\n4\n" goes: 2 of 8 bytes stay.
        assert_eq!(pairs(&[file(1, "a", "1\n2\n3\n4\n")], &[file(2, "b", "1\n5\n6\n7\n")]), []);
        // "c\n" and "dd\n" go: 2 of 7 bytes stay.
        assert_eq!(pairs(&[file(1, "a", "ab\nc\ndd\n")], &[file(2, "b", "ab\n")]), []);
    }

    #[test]
    fn the_larger_file_sets_the_scale() {
        // Nothing of "a\n" goes, but the new file is four times its size: 2 / 8.
        assert_eq!(pairs(&[file(1, "a", "a\n")], &[file(2, "b", "a\nb\nc\nd\n")]), []);
    }

    #[test]
    fn sizes_at_half_are_compared() {
        // 4 bytes against 8: the sizes allow the threshold, and all 4 stay.
        assert_eq!(pairs(&[file(1, "a", "1\n2\n")], &[file(2, "b", "1\n2\n3\n4\n")]), [(0, 0)]);
    }

    #[test]
    fn the_most_similar_deleted_file_wins() {
        let deleted = [file(1, "s1", "1\n2\n8\n9\n"), file(2, "s2", "1\n2\n3\n9\n")];
        assert_eq!(pairs(&deleted, &[file(3, "d", "1\n2\n3\n4\n")]), [(1, 0)]);
    }

    #[test]
    fn a_tie_goes_to_the_deleted_file_of_the_same_name() {
        // Both keep 6 of 8 bytes; `x.rs` comes later in order.
        let deleted = [file(1, "b.rs", "1\n2\n3\n9\n"), file(2, "a/x.rs", "1\n2\n3\n8\n")];
        assert_eq!(pairs(&deleted, &[file(3, "dir/x.rs", "1\n2\n3\n4\n")]), [(1, 0)]);
        // The same for identical bytes.
        let deleted = [file(1, "a/y.rs", "x\n"), file(1, "b/x.rs", "x\n")];
        assert_eq!(pairs(&deleted, &[file(1, "c/x.rs", "x\n")]), [(1, 0)]);
    }

    #[test]
    fn a_tie_without_a_name_goes_to_the_first_by_identity_then_location() {
        let deleted = [file(2, "a", "1\n2\n3\n9\n"), file(1, "z", "1\n2\n3\n8\n")];
        assert_eq!(pairs(&deleted, &[file(3, "d", "1\n2\n3\n4\n")]), [(1, 0)]);
        let deleted = [file(1, "z", "x\n"), file(1, "m", "x\n")];
        assert_eq!(pairs(&deleted, &[file(1, "d", "x\n")]), [(1, 0)]);
    }

    #[test]
    fn an_identity_match_skips_other_ids_on_both_sides_of_it() {
        // In ID order the deleted files run 1, 2, 2, 3: the match is in the middle. Binary,
        // so only the identity pass pairs them.
        let deleted = [
            file(3, "c", "\0c\n"),
            file(2, "z/x", "\0x\n"),
            file(1, "a", "\0a\n"),
            file(2, "y/x", "\0x\n"),
        ];
        assert_eq!(pairs(&deleted, &[file(2, "x", "\0x\n")]), [(3, 0)]);
    }

    #[test]
    fn a_deleted_file_is_renamed_once_by_the_first_added_file_in_order() {
        let added = [file(1, "b", "x\n"), file(1, "a", "x\n")];
        assert_eq!(pairs(&[file(1, "s", "x\n")], &added), [(0, 1)]);
        // Added files go in order of identity: `b`, id 2, before `a`, id 3.
        let added = [file(3, "a", "1\n2\n3\n5\n"), file(2, "b", "1\n2\n3\n6\n")];
        assert_eq!(pairs(&[file(1, "s", "1\n2\n3\n4\n")], &added), [(0, 1)]);
    }

    #[test]
    fn exact_matches_come_before_similar_ones() {
        // `a` sorts first and is similar; `b` is identical, so it takes the deleted file.
        let added = [file(1, "a", "1\n2\n3\n5\n"), file(2, "b", "1\n2\n3\n4\n")];
        assert_eq!(pairs(&[file(2, "s", "1\n2\n3\n4\n")], &added), [(0, 1)]);
    }

    #[test]
    fn an_empty_added_file_is_never_a_rename() {
        assert_eq!(pairs(&[file(1, "a", "")], &[file(1, "b", "")]), []);
        assert_eq!(pairs(&[file(1, "a", "x\n")], &[file(2, "b", "")]), []);
    }

    #[test]
    fn binary_files_match_only_when_identical() {
        assert_eq!(pairs(&[file(1, "a", "\0x\n")], &[file(1, "b", "\0x\n")]), [(0, 0)]);
        let deleted = [file(1, "a", "\0\n2\n3\n4\n")];
        assert_eq!(pairs(&deleted, &[file(2, "b", "\0\n2\n3\n5\n")]), []);
        assert_eq!(pairs(&[file(1, "a", "1\n2\n3\n4\n")], &[file(2, "b", "\0\n2\n3\n4\n")]), []);
        // A binary deleted file, though the text keeps 6 of its 8 bytes.
        assert_eq!(pairs(&[file(1, "a", "\0\n2\n3\n4\n")], &[file(2, "b", "1\n2\n3\n4\n")]), []);
    }

    #[test]
    fn past_the_limit_only_exact_matches_count() {
        let deleted = [file(1, "a", "1\n2\n3\n4\n"), file(9, "z", "q\n")];
        let added = [file(2, "b", "1\n2\n3\n5\n"), file(8, "y", "r\n")];
        let found = |deleted: &[File<'_>], limit| run(deleted, &added, limit).0;
        // 2 × 2 is the limit squared: the search runs.
        assert_eq!(found(&deleted, 2), [(0, 0)]);
        // 3 × 2 is past it.
        let more = [deleted[0], deleted[1], file(7, "x", "s\n")];
        assert_eq!(found(&more, 2), []);
        // An exact match still counts and leaves 4 × 1 open, within the limit. Counted with
        // the matched deleted file, 5 × 1 would pass it.
        let exact =
            [deleted[0], deleted[1], file(8, "w", "r\n"), file(6, "v", "t\n"), file(5, "u", "o\n")];
        assert_eq!(found(&exact, 2), [(0, 0), (2, 1)]);
    }

    #[test]
    fn past_the_limit_nothing_is_loaded() {
        let deleted = [file(1, "a", "1\n2\n3\n4\n"), file(9, "z", "q\n"), file(7, "x", "s\n")];
        let added = [file(2, "b", "1\n2\n3\n5\n"), file(8, "y", "r\n")];
        assert_eq!(run(&deleted, &added, 2).1, []);
    }

    #[test]
    fn an_exact_match_loads_nothing() {
        assert_eq!(loads(&[file(1, "a", "x\n")], &[file(1, "b", "x\n")]), []);
    }

    /// The sorted pairs a search keeping at most `cache` source bytes finds, and each load
    /// in the order made.
    fn with_cache(sources: &[File<'_>], added: &[File<'_>], source: Source, cache: usize) -> Run {
        let loads = RefCell::new(Vec::new());
        let load = |group, ix: usize| {
            loads.borrow_mut().push((group, ix));
            let files = if group == Group::Added { added } else { sources };
            Ok::<_, ()>(files[ix].bytes.as_bytes().to_vec())
        };
        let mut pairs =
            search(&candidates(sources), &candidates(added), source, LIMIT, cache, load)
                .expect("the loads succeed");
        pairs.sort_unstable();
        (pairs, loads.into_inner())
    }

    #[test]
    fn a_source_the_cache_cannot_hold_loads_again_and_the_pairs_stay() {
        // `x` matches `x2` exactly and is too long to compare with the others. `c` keeps half
        // of `a`'s bytes; `d` matches nothing. Both sources fit `d` by size.
        let sources = [file(1, "a", "a\nz\n"), file(2, "b", "b\nb\n"), file(5, "x", "xxxxxxxxx\n")];
        let added = [file(3, "c", "a\nq\n"), file(4, "d", "y\ny\n"), file(5, "x2", "xxxxxxxxx\n")];
        let pairs = vec![(0, 0), (2, 2)];
        // Copies: `a` stays a source after it pairs, so `d` compares with both.
        let (m, a) = (Group::Modified, Group::Added);
        let all = [(a, 0), (m, 0), (m, 1), (a, 1)];
        assert_eq!(
            with_cache(&sources, &added, Source::Modified, UNBOUNDED),
            (pairs.clone(), all.to_vec())
        );
        // Room for one 4-byte source: `a` stays, `b` goes and loads again.
        let one = [(a, 0), (m, 0), (m, 1), (a, 1), (m, 1)];
        assert_eq!(
            with_cache(&sources, &added, Source::Modified, 4),
            (pairs.clone(), one.to_vec())
        );
        // A byte short of one source: both load again.
        let none = [(a, 0), (m, 0), (m, 1), (a, 1), (m, 0), (m, 1)];
        assert_eq!(
            with_cache(&sources, &added, Source::Modified, 3),
            (pairs.clone(), none.to_vec())
        );
        // Renames: `a` pairs with `c` and leaves the search; only `b` loads again.
        let d = Group::Deleted;
        let none = [(a, 0), (d, 0), (d, 1), (a, 1), (d, 1)];
        assert_eq!(with_cache(&sources, &added, Source::Deleted, 0), (pairs, none.to_vec()));
    }

    #[test]
    fn the_cache_counts_the_bytes_a_source_loads() {
        // The source's candidate says 2 bytes; it loads 4, which a cache of 3 cannot hold.
        let sources = candidates(&[file(1, "a", "a\n")]);
        let added = candidates(&[file(2, "b", "a\n"), file(3, "c", "a\n")]);
        let run = |cache| {
            let loads = RefCell::new(Vec::new());
            let pairs = search(&sources, &added, Source::Deleted, LIMIT, cache, |group, ix| {
                loads.borrow_mut().push((group, ix));
                Ok::<_, ()>(if group == Group::Added { b"a\n".to_vec() } else { b"aaa\n".to_vec() })
            })
            .expect("the loads succeed");
            (pairs, loads.into_inner())
        };
        let (a, d) = (Group::Added, Group::Deleted);
        assert_eq!(run(3), (vec![], vec![(a, 0), (d, 0), (a, 1), (d, 0)]));
        assert_eq!(run(4), (vec![], vec![(a, 0), (d, 0), (a, 1)]));
    }

    #[test]
    fn sizes_too_far_apart_load_nothing() {
        // 2 bytes against 8 can keep at most a quarter.
        assert_eq!(loads(&[file(1, "a", "a\n")], &[file(2, "b", "a\nb\nc\nd\n")]), []);
        // Binary and empty files load nothing either.
        assert_eq!(loads(&[file(1, "a", "\0\n2\n3\n4\n")], &[file(2, "b", "1\n2\n3\n4\n")]), []);
        assert_eq!(loads(&[file(1, "a", "1\n")], &[file(2, "b", "")]), []);
    }

    #[test]
    fn each_file_loads_once_and_a_paired_file_is_not_loaded_again() {
        // Both added files compare with both deleted ones; `s1` pairs with `d1` first.
        let deleted = [file(1, "s1", "1\n2\n3\n4\n"), file(2, "s2", "5\n6\n7\n8\n")];
        let added = [file(3, "d1", "1\n2\n3\n9\n"), file(4, "d2", "5\n6\n7\n9\n")];
        let (pairs, loads) = run(&deleted, &added, LIMIT);
        assert_eq!(pairs, [(0, 0), (1, 1)]);
        assert_eq!(
            loads,
            [(Group::Added, 0), (Group::Deleted, 0), (Group::Deleted, 1), (Group::Added, 1),]
        );
    }

    /// Bytes that count how many source files the search holds at once.
    struct Held {
        bytes: Vec<u8>,
        count: Option<Rc<Count>>,
    }

    #[derive(Default)]
    struct Count {
        now: Cell<usize>,
        most: Cell<usize>,
    }

    impl AsRef<[u8]> for Held {
        fn as_ref(&self) -> &[u8] {
            &self.bytes
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            if let Some(count) = &self.count {
                count.now.set(count.now.get() - 1);
            }
        }
    }

    /// The most source files `search` keeping at most `cache` source bytes held at once, and
    /// its sorted pairs.
    fn most_held(
        sources: &[File<'_>],
        added: &[File<'_>],
        source: Source,
        cache: usize,
    ) -> (usize, Vec<(usize, usize)>) {
        let count = Rc::new(Count::default());
        let load = |group, ix: usize| -> Result<Held, ()> {
            if group == Group::Added {
                return Ok(Held { bytes: added[ix].bytes.as_bytes().to_vec(), count: None });
            }
            count.now.set(count.now.get() + 1);
            count.most.set(count.most.get().max(count.now.get()));
            Ok(Held {
                bytes: sources[ix].bytes.as_bytes().to_vec(),
                count: Some(Rc::clone(&count)),
            })
        };
        let mut found =
            search(&candidates(sources), &candidates(added), source, LIMIT, cache, load)
                .expect("the loads succeed");
        found.sort_unstable();
        (count.most.get(), found)
    }

    #[test]
    fn with_one_added_file_each_deleted_file_goes_after_its_comparison() {
        let deleted = [file(1, "a", "1\n2\n"), file(2, "b", "3\n4\n"), file(3, "c", "5\n6\n")];
        let added = [file(4, "d", "7\n8\n")];
        assert_eq!(most_held(&deleted, &added, Source::Deleted, UNBOUNDED), (1, vec![]));
    }

    #[test]
    fn a_source_goes_once_no_later_added_file_can_match_it_by_size() {
        // `big` fits only `d1`, which comes first; `small` fits only `d2`. Each source is
        // held for its one comparison. Under copies, `small` copies to `d2`.
        let modified = [file(1, "big", "1\n2\n3\n4\n5\n6\n"), file(2, "small", "x\ny\n")];
        let added = [file(3, "d1", "7\n8\n9\n0\n7\n8\n"), file(4, "d2", "x\nz\n")];
        assert_eq!(most_held(&modified, &added, Source::Modified, UNBOUNDED), (1, vec![(1, 1)]));
    }

    #[test]
    fn an_empty_cache_holds_one_source_at_a_time() {
        // `c` keeps half of `a`, `d` half of `b`; both sources fit both added files by size.
        let modified = [file(1, "a", "1\n2\n"), file(2, "b", "3\n4\n")];
        let added = [file(3, "c", "1\n5\n"), file(4, "d", "3\n6\n")];
        let pairs = vec![(0, 0), (1, 1)];
        assert_eq!(most_held(&modified, &added, Source::Modified, UNBOUNDED), (2, pairs.clone()));
        assert_eq!(most_held(&modified, &added, Source::Modified, 0), (1, pairs));
    }

    /// The copies under `limit`, as sorted `(modified, added)` pairs, and each load in order.
    fn run_copies(modified: &[File<'_>], added: &[File<'_>], limit: usize) -> Run {
        let loads = RefCell::new(Vec::new());
        let load = |group, ix: usize| -> Result<Vec<u8>, ()> {
            loads.borrow_mut().push((group, ix));
            let files = match group {
                Group::Modified => modified,
                Group::Added => added,
                Group::Deleted => panic!("a copy search loads no deleted file"),
            };
            Ok(files[ix].bytes.as_bytes().to_vec())
        };
        let found =
            copies_within(&candidates(modified), &candidates(added), limit, UNBOUNDED, load)
                .expect("the loads succeed");
        let mut pairs: Vec<_> = found.into_iter().map(|c| (c.modified, c.added)).collect();
        pairs.sort_unstable();
        (pairs, loads.into_inner())
    }

    fn copy_pairs(modified: &[File<'_>], added: &[File<'_>]) -> Vec<(usize, usize)> {
        run_copies(modified, added, LIMIT).0
    }

    #[test]
    fn identical_bytes_to_a_modified_file_are_a_copy() {
        assert_eq!(copy_pairs(&[file(1, "a.txt", "x\n")], &[file(1, "b/c.txt", "x\n")]), [(0, 0)]);
    }

    #[test]
    fn one_modified_file_is_the_source_of_many_copies() {
        // Two identical copies and one similar one: 6 of 8 bytes stay.
        let added = [
            file(1, "b", "1\n2\n3\n4\n"),
            file(1, "c", "1\n2\n3\n4\n"),
            file(2, "d", "1\n2\n3\n5\n"),
        ];
        assert_eq!(copy_pairs(&[file(1, "a", "1\n2\n3\n4\n")], &added), [(0, 0), (0, 1), (0, 2)]);
    }

    #[test]
    fn a_copy_keeps_at_least_half_the_bytes() {
        // 3 of 6 bytes stay, exactly the threshold.
        assert_eq!(copy_pairs(&[file(1, "a", "ab\ncd\n")], &[file(2, "b", "ab\nxy\n")]), [(0, 0)]);
        // 2 of 8 bytes stay.
        assert_eq!(
            copy_pairs(&[file(1, "a", "1\n2\n3\n4\n")], &[file(2, "b", "1\n5\n6\n7\n")]),
            []
        );
    }

    #[test]
    fn a_copy_takes_the_most_similar_modified_file_then_its_name_then_the_order() {
        // `s2` keeps 6 of 8 bytes, `s1` 4.
        let modified = [file(1, "s1", "1\n2\n8\n9\n"), file(2, "s2", "1\n2\n3\n9\n")];
        assert_eq!(copy_pairs(&modified, &[file(3, "d", "1\n2\n3\n4\n")]), [(1, 0)]);
        // A tie: both keep 6 of 8; `a/x.rs` has the added file's name.
        let modified = [file(1, "b.rs", "1\n2\n3\n9\n"), file(2, "a/x.rs", "1\n2\n3\n8\n")];
        assert_eq!(copy_pairs(&modified, &[file(3, "dir/x.rs", "1\n2\n3\n4\n")]), [(1, 0)]);
        // A tie without the name goes to the lower identity.
        let modified = [file(2, "a", "1\n2\n3\n9\n"), file(1, "z", "1\n2\n3\n8\n")];
        assert_eq!(copy_pairs(&modified, &[file(3, "d", "1\n2\n3\n4\n")]), [(1, 0)]);
        // Identical bytes: the same name first, else the first location.
        let modified = [file(1, "a/y.rs", "x\n"), file(1, "b/x.rs", "x\n")];
        assert_eq!(copy_pairs(&modified, &[file(1, "c/x.rs", "x\n")]), [(1, 0)]);
        let modified = [file(1, "z", "x\n"), file(1, "m", "x\n")];
        assert_eq!(copy_pairs(&modified, &[file(1, "d", "x\n")]), [(1, 0)]);
    }

    #[test]
    fn an_empty_added_file_is_never_a_copy_and_binary_files_copy_only_when_identical() {
        assert_eq!(copy_pairs(&[file(1, "a", "")], &[file(1, "b", "")]), []);
        assert_eq!(copy_pairs(&[file(1, "a", "\0x\n")], &[file(1, "b", "\0x\n")]), [(0, 0)]);
        assert_eq!(
            copy_pairs(&[file(1, "a", "\0\n2\n3\n4\n")], &[file(2, "b", "\0\n2\n3\n5\n")]),
            []
        );
        assert_eq!(
            copy_pairs(&[file(1, "a", "\0\n2\n3\n4\n")], &[file(2, "b", "1\n2\n3\n4\n")]),
            []
        );
    }

    #[test]
    fn past_the_limit_only_exact_copies_count() {
        let modified = [file(1, "a", "1\n2\n3\n4\n"), file(9, "z", "q\n")];
        let added = [file(2, "b", "1\n2\n3\n5\n"), file(8, "y", "r\n")];
        // 2 × 2 is the limit squared: the search runs.
        assert_eq!(run_copies(&modified, &added, 2).0, [(0, 0)]);
        // 2 × 3 is past it, and nothing loads.
        let more = [added[0], added[1], file(7, "x", "s\n")];
        assert_eq!(run_copies(&modified, &more, 2), (vec![], vec![]));
        // A source copied exactly stays a source. After the exact copy, 3 modified files
        // times 1 added file is within the limit; times 2 is past it.
        let modified = [modified[0], modified[1], file(8, "w", "r\n")];
        assert_eq!(run_copies(&modified, &added, 2).0, [(0, 0), (2, 1)]);
        let added = [added[0], added[1], file(7, "x", "s\n")];
        assert_eq!(run_copies(&modified, &added, 2).0, [(2, 1)]);
    }

    #[test]
    fn a_modified_file_loads_once_for_every_added_file() {
        let modified = [file(1, "s", "1\n2\n3\n4\n")];
        let added = [file(2, "d1", "1\n2\n3\n9\n"), file(3, "d2", "1\n2\n3\n8\n")];
        let (pairs, loads) = run_copies(&modified, &added, LIMIT);
        assert_eq!(pairs, [(0, 0), (0, 1)]);
        assert_eq!(loads, [(Group::Added, 0), (Group::Modified, 0), (Group::Added, 1)]);
    }

    #[test]
    fn an_exact_copy_loads_nothing() {
        assert_eq!(run_copies(&[file(1, "a", "x\n")], &[file(1, "b", "x\n")], LIMIT).1, []);
    }

    #[test]
    fn a_failed_copy_load_is_returned() {
        let modified = candidates(&[file(1, "a", "1\n2\n3\n4\n")]);
        let added = candidates(&[file(2, "b", "1\n2\n3\n5\n")]);
        let found =
            copies(&modified, &added, UNBOUNDED, |group, ix| Err::<Vec<u8>, _>((group, ix)));
        assert_eq!(found, Err((Group::Added, 0)));
    }

    #[test]
    fn a_failed_load_is_returned() {
        let deleted = candidates(&[file(1, "a", "1\n2\n3\n4\n")]);
        let added = candidates(&[file(2, "b", "1\n2\n3\n5\n")]);
        let found =
            renames(&deleted, &added, UNBOUNDED, |group, ix| Err::<Vec<u8>, _>((group, ix)));
        assert_eq!(found, Err((Group::Added, 0)));
    }
}
