# gix issues

This file lists the known problems in `gix` 0.90 (`gix-index` 0.58) that affect triad. It gives the answer of triad to each problem.

## No status of a sparse index

`gix_diff::index` refuses an index with directory entries: `Cannot diff indices that contain sparse entries`. gix has no function that expands a sparse index into one entry for each file. `git sparse-checkout set --sparse-index` writes such an index.

triad refuses a sparse index before a listing of `split`, `stage`, `unstage` or `discard` in git. The message tells the user to run `git sparse-checkout reapply --no-sparse-index`. That command keeps the sparse checkout and writes a full index.

## The index writer keeps only three extensions

`gix_index::State::write_to` writes the tree cache, the sparse-index marker and the end-of-index entry. It does not write the resolve-undo (`REUC`), untracked cache (`UNTR`) or file system monitor (`FSMN`) extensions. It has no hook to add one. gix reads and writes a split index as one whole index, without its `link`.

In git, a `resolve` save with all conflicts resolved (spec §7.4) writes the index again through gix. The results are:

- The resolved path gets no resolve-undo record. `git checkout -m PATH` cannot recreate its conflict, as it can after `git add`.
- The save removes the resolve-undo records of other paths, from earlier `git add` commands.
- git builds the untracked cache and the file system monitor data again when it runs next.

triad accepts these results. To write `REUC` itself, triad must splice an extension into the output of gix. It must then calculate the end-of-index entry and the checksum again.

## The index writer does not mark hidden edits

git trusts the size and times of an index entry when the index is newer than the file. An edit in the second of the index can keep both. Before git writes a newer index, it compares the content of these files. It sets the size of a changed entry to 0. `gix_index::State::write_to` does not do this, and git then never shows the edit.

`GitRepository::mark_hidden_edits` does it for triad before each write.
