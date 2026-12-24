//! The recovery journal of a session (spec §6.2): its commands, its file and its writes.
//! [`Recovery`] builds each write, which shares its commands; the front end runs the write,
//! its encoding and its sync on a background thread, since a sync can take tens of
//! milliseconds, and holds the tasks.

use std::fs::{File, TryLockError};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use crate::io::write_private;
use merge_content::ByteLimit;
use merge_core::document::{Command, Start};
use merge_core::journal::{InputHashes, JOURNAL_EXTENSION, Journal, input_hashes, write_command};
use merge_core::merge3::Inputs;
use same_file::Handle;
use serde::Serialize;
use serde::de::DeserializeOwned;

const SECONDS_PER_DAY: u64 = 24 * 60 * 60;
const JOURNAL_MAX_AGE_DAYS: u64 = 30;
/// A journal not written for this long is deleted.
const JOURNAL_MAX_AGE: Duration = Duration::from_secs(JOURNAL_MAX_AGE_DAYS * SECONDS_PER_DAY);
/// The extension of the file beside a journal that the session owning the journal locks.
pub const LOCK_EXTENSION: &str = "lock";
/// How many times a claim opens the lock file again when its owner deleted it between the
/// open and the lock.
const CLAIM_TRIES: usize = 3;

/// Delete the journals in `dir` older than [`JOURNAL_MAX_AGE`] at `now` that no session holds,
/// and the lock files a crash left that old. A file that cannot be deleted is logged and stays,
/// since it costs only disk space.
pub fn prune(dir: &Path, now: SystemTime) {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => {
            tracing::warn!(%error, dir = %dir.display(), "cannot list the journals");
            return;
        }
    };
    for entry in entries {
        if let Err(error) = entry.and_then(|entry| prune_entry(&entry.path(), now)) {
            tracing::warn!(%error, dir = %dir.display(), "cannot delete an old journal");
        }
    }
}

fn prune_entry(path: &Path, now: SystemTime) -> io::Result<()> {
    let Some(extension) = path.extension() else {
        return Ok(());
    };
    let journal = extension == JOURNAL_EXTENSION;
    if !journal && extension != LOCK_EXTENSION {
        return Ok(());
    }
    let metadata = std::fs::symlink_metadata(path)?;
    if !expired(&metadata, now)? {
        return Ok(());
    }
    if journal {
        return remove_free_journal(path, now);
    }
    if !metadata.is_file() {
        return Ok(());
    }
    remove_free_lock(path, File::options().write(true).open(path)?)
}

/// Whether a file with `metadata` was last written more than [`JOURNAL_MAX_AGE`] before `now`.
fn expired(metadata: &std::fs::Metadata, now: SystemTime) -> io::Result<bool> {
    // A file written in the future has no age, and `duration_since` fails.
    Ok(now.duration_since(metadata.modified()?).is_ok_and(|age| age > JOURNAL_MAX_AGE))
}

/// Delete the journal at `path` when no session holds it and it is still past
/// [`JOURNAL_MAX_AGE`] at `now`. Prune claims the journal as a session does and checks its age
/// again under the claim, since its owner may have written it and ended since the first check.
/// The claim lasts through the delete, so no session claims the journal meanwhile.
fn remove_free_journal(path: &Path, now: SystemTime) -> io::Result<()> {
    let lock_path = path.with_extension(LOCK_EXTENSION);
    let Some(file) = lock(&lock_path)? else {
        return Ok(());
    };
    let _claim = JournalLock { path: lock_path, _file: file };
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if expired(&metadata, now)? => std::fs::remove_file(path),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Delete the lock file at `path`, opened as `file`, when no session holds it: a live session
/// holds its lock, so only a crash leaves one free. A file no longer at the path, deleted and
/// claimed again since the open, stays.
fn remove_free_lock(path: &Path, file: File) -> io::Result<()> {
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(()),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    let file = Handle::from_file(file)?;
    match Handle::from_path(path) {
        Ok(current) if current == file => std::fs::remove_file(path),
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Why a session keeps no journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Off {
    /// Another session on the same inputs and output holds the journal.
    Shared,
    /// The journal cannot be locked, so another session could share it.
    Unlocked,
    /// The journal grew past `mib` MiB, the most a restore reads.
    Full { mib: u64 },
    /// The journal a crashed session left did not restore under this run's settings, such
    /// as its read limit, and stays for a run whose settings restore it.
    Kept,
}

/// A session's exclusive lock on the file beside its journal. Dropping it deletes the file,
/// then unlocks it.
#[derive(Debug)]
struct JournalLock {
    path: PathBuf,
    /// Holds the lock until the field drops, after [`JournalLock::drop`] deletes the file.
    _file: Handle,
}

impl Drop for JournalLock {
    fn drop(&mut self) {
        // A session that opened the file before the deletion finds it gone from the path once
        // it holds the lock, and claims the next one.
        match std::fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            // Pruning deletes it once it is old, and a later session claims it meanwhile.
            Err(error) => {
                let path = self.path.display();
                tracing::warn!(%error, %path, "cannot delete the journal's lock");
            }
        }
    }
}

/// A session's claim on its journal.
#[derive(Debug)]
enum Claim {
    /// The session owns the journal until the lock drops.
    Owned { _lock: JournalLock },
    /// Another session holds it, or it cannot be locked.
    Refused(Off),
}

impl Claim {
    /// Claim the journal at `journal` by locking the file beside it.
    fn take(journal: &Path) -> Self {
        let path = journal.with_extension(LOCK_EXTENSION);
        match lock(&path) {
            Ok(Some(file)) => Self::Owned { _lock: JournalLock { path, _file: file } },
            Ok(None) => {
                tracing::info!(path = %journal.display(), "another session holds the journal");
                Self::Refused(Off::Shared)
            }
            Err(error) => {
                // Unlocked writes could replace another session's journal; the merge goes on
                // without one.
                tracing::warn!(%error, path = %path.display(), "cannot lock the journal");
                Self::Refused(Off::Unlocked)
            }
        }
    }

    /// Why the session keeps no journal: none when it owns it.
    fn off(&self) -> Option<Off> {
        match self {
            Self::Owned { .. } => None,
            Self::Refused(off) => Some(*off),
        }
    }
}

/// The lock on the file at `path`, or none when another session holds it.
fn lock(path: &Path) -> io::Result<Option<Handle>> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    for _ in 0..CLAIM_TRIES {
        let file = File::options().write(true).create(true).truncate(false).open(path)?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        let file = Handle::from_file(file)?;
        match Handle::from_path(path) {
            Ok(current) if current == file => return Ok(Some(file)),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::other("the lock file changed at every try"))
}

/// The claim of one session, shared with the thread that hashes its inputs: whichever names
/// the journal first claims it.
type ClaimSlot = Arc<Mutex<Option<Claim>>>;

/// Why the session cannot own the journal at `path`, claiming it if no one has yet; none
/// when it owns it.
fn claim_in(slot: &ClaimSlot, path: &Path) -> Option<Off> {
    // A claim is stored whole, so a panic holding the lock leaves it intact.
    let mut claim = slot.lock().unwrap_or_else(PoisonError::into_inner);
    claim.get_or_insert_with(|| Claim::take(path)).off()
}

/// The journal at `path`, read under `limit`, if it has this format and holds commands.
fn read_saved<C: DeserializeOwned>(path: &Path, limit: ByteLimit) -> Option<Journal<C>> {
    let journal = match limit.read_file(path) {
        Ok(bytes) => Journal::read(&bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => {
            tracing::warn!(%error, "cannot read the journal");
            return None;
        }
    };
    match journal {
        Ok(journal) if !journal.is_current() => {
            tracing::warn!("the journal has another format, so it is not offered");
            None
        }
        Ok(journal) => (!journal.commands().is_empty()).then_some(journal),
        Err(error) => {
            tracing::warn!(%error, "the journal does not parse");
            None
        }
    }
}

/// The journal file of a session whose inputs are still hashing: hashing them names it.
#[derive(Debug, Clone)]
pub struct Locator {
    dir: PathBuf,
    name: Option<PathBuf>,
    limit: ByteLimit,
    claim: ClaimSlot,
}

/// The inputs' hashes, and the journal a crashed session left for them.
#[derive(Debug)]
pub struct FoundJournal<C = Command> {
    pub hashes: InputHashes,
    pub saved: Option<Journal<C>>,
}

impl Locator {
    /// Hash `inputs`, which start from `start`, claim the journal they name and read it.
    /// A journal this session cannot claim is not read. Slow: the hashes take 100 ms per input
    /// at 1M lines.
    #[must_use]
    pub fn find(&self, inputs: &Inputs, start: &Start) -> FoundJournal {
        self.find_hashed(input_hashes(inputs), start)
    }

    /// Claim the journal that inputs with `hashes`, which start from `start`, name, and read
    /// it. A journal this session cannot claim is not read.
    #[must_use]
    pub fn find_hashed<C: DeserializeOwned>(
        &self,
        hashes: InputHashes,
        start: &Start,
    ) -> FoundJournal<C> {
        let path = self.path(&hashes, start);
        let owned = claim_in(&self.claim, &path).is_none();
        let saved = owned.then(|| read_saved(&path, self.limit)).flatten();
        FoundJournal { hashes, saved }
    }

    /// The directory the journals live in.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, hashes: &InputHashes, start: &Start) -> PathBuf {
        let journal = Journal::with_hashes(hashes.clone(), start.clone());
        self.dir.join(journal.file_name(self.name.as_deref()))
    }
}

/// Lets one generation of a journal's file operations through until it closes, in order with
/// every other generation's. An operation holds `order`, which all generations share, while
/// it runs, and runs only while its own generation is open. [`Gate::close`] does not wait: a
/// running operation ends first, and one that starts later skips.
#[derive(Clone, Debug)]
struct Gate {
    open: Arc<AtomicBool>,
    order: Arc<Mutex<()>>,
}

impl Gate {
    fn new() -> Self {
        Self { open: Arc::new(AtomicBool::new(true)), order: Arc::new(Mutex::new(())) }
    }

    /// The next generation, in order after this one's.
    fn next(&self) -> Self {
        Self { open: Arc::new(AtomicBool::new(true)), order: Arc::clone(&self.order) }
    }

    fn close(&self) {
        // The lock orders this store before every operation that starts after a later
        // generation's, so the flag guards no other data.
        self.open.store(false, Ordering::Relaxed);
    }

    /// Wait for the running operation; then whether this generation is still open.
    fn enter(&self) -> (MutexGuard<'_, ()>, bool) {
        // The lock guards no data, so a panic holding it leaves nothing broken.
        let running = self.order.lock().unwrap_or_else(PoisonError::into_inner);
        (running, self.open.load(Ordering::Relaxed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteMode {
    /// Replace the file with the whole journal.
    Whole,
    /// Add the commands the file lacks to its end.
    Append,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Written {
    Done,
    /// The gate closed before the write could start.
    Skipped,
    /// The file would pass the limit a restore reads under, so the write deleted it.
    Full,
}

/// One write of the journal file. It shares the journal's commands and encodes them as it
/// runs, off the UI thread.
#[derive(Debug)]
pub struct Write<C = Command> {
    pub path: PathBuf,
    pub mode: WriteMode,
    /// The journal's header, which a whole write puts first.
    header: Arc<Journal<C>>,
    /// The commands the write adds: all of them for a whole write.
    commands: Vec<Arc<C>>,
    /// The most bytes the file may hold: what a restore reads.
    limit: ByteLimit,
    gate: Gate,
}

impl<C: Serialize> Write<C> {
    /// Encode, write and sync the lines, unless the gate has closed. A file that would pass
    /// the limit is deleted instead.
    ///
    /// # Errors
    ///
    /// The I/O error of a write that fails, or of a line that does not encode. An append to
    /// a missing file fails with [`io::ErrorKind::NotFound`].
    pub fn run(&self) -> io::Result<Written> {
        let (_running, open) = self.gate.enter();
        if !open {
            return Ok(Written::Skipped);
        }
        match self.mode {
            WriteMode::Whole => {
                let Some(bytes) = self.encode(self.limit.bytes())? else {
                    return remove(&self.path).map(|()| Written::Full);
                };
                if let Some(dir) = self.path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                write_private(&self.path, &bytes).map_err(|e| e.source)?;
            }
            WriteMode::Append => {
                let mut file = std::fs::OpenOptions::new().append(true).open(&self.path)?;
                let room = self.limit.bytes().saturating_sub(file.metadata()?.len());
                let Some(bytes) = self.encode(room)? else {
                    drop(file);
                    return remove(&self.path).map(|()| Written::Full);
                };
                file.write_all(&bytes)?;
                file.sync_data()?;
            }
        }
        Ok(Written::Done)
    }

    /// The write's lines, or none once they pass `room` bytes.
    fn encode(&self, room: u64) -> io::Result<Option<Vec<u8>>> {
        let mut out = Bounded { bytes: Vec::new(), room, passed: false };
        let encoded = match self.mode {
            WriteMode::Whole => self.header.write_header(&mut out),
            WriteMode::Append => Ok(()),
        }
        .and_then(|()| self.commands.iter().try_for_each(|c| write_command(&mut out, &**c)));
        match encoded {
            Ok(()) => Ok(Some(out.bytes)),
            Err(_) if out.passed => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}

/// A buffer that refuses to grow past `room` bytes.
struct Bounded {
    bytes: Vec<u8>,
    room: u64,
    /// A write would have passed `room`.
    passed: bool,
}

impl io::Write for Bounded {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let len = self.bytes.len().saturating_add(buf.len());
        if u64::try_from(len).map_or(true, |len| len > self.room) {
            self.passed = true;
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The removal of the journal file, after any write running.
#[derive(Debug)]
pub struct Removal {
    pub path: PathBuf,
    gate: Gate,
}

impl Removal {
    /// Remove the file, unless the gate has closed. A missing file counts as removed.
    ///
    /// # Errors
    ///
    /// The I/O error of a removal that fails.
    pub fn run(&self) -> io::Result<Written> {
        let (_running, open) = self.gate.enter();
        if !open {
            return Ok(Written::Skipped);
        }
        remove(&self.path).map(|()| Written::Done)
    }
}

/// Remove the file at `path`; a missing file counts as removed.
fn remove(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// What the journal file holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OnDisk {
    /// Not known, so the next write replaces it whole: before the first write, after a
    /// restore and after a failed write.
    Unknown,
    /// This many commands, which later writes append to.
    Commands(usize),
    /// A removal runs, and no write starts until it ends.
    Removing,
    /// A crashed session's journal, offered for a restore. No write replaces it until the
    /// answer: a crash while the offer is open still finds it.
    Offered,
}

/// What a journal holds a line of.
pub trait Line: Serialize + DeserializeOwned {}

impl<T: Serialize + DeserializeOwned> Line for T {}

/// This session's journal and its writes. `C` is what the journal holds a line of: a merge's
/// [`Command`], or a step of a session on several files.
pub struct Recovery<C = Command> {
    dir: PathBuf,
    /// The path that names the journal: the output, or what stands in for it (spec §6.2).
    name: Option<PathBuf>,
    /// The most bytes a read of a saved journal takes.
    limit: ByteLimit,
    log: Log<C>,
    on_disk: OnDisk,
    gate: Gate,
    claim: ClaimSlot,
    /// Why the session keeps no journal, once it knows.
    off: Option<Off>,
}

/// The journal, once the inputs' hashes have named its file.
enum Log<C> {
    /// The inputs hash off the UI thread. Commands wait here until they finish.
    Hashing { commands: Vec<Arc<C>> },
    /// The writes share the header and the commands, and encode them off the UI thread.
    Ready {
        path: PathBuf,
        /// The journal's header: a journal without commands.
        header: Arc<Journal<C>>,
        commands: Vec<Arc<C>>,
    },
}

impl Recovery {
    /// A merge's journal, as [`Recovery::hashing`] makes it.
    #[must_use]
    pub fn new(dir: PathBuf, name: Option<PathBuf>) -> Self {
        Self::hashing(dir, name)
    }
}

impl<C: Line> Recovery<C> {
    /// A journal in `dir`, named for `name`, whose inputs are still hashing. A saved journal
    /// reads under [`ByteLimit::DEFAULT`].
    #[must_use]
    pub fn hashing(dir: PathBuf, name: Option<PathBuf>) -> Self {
        Self {
            dir,
            name,
            limit: ByteLimit::DEFAULT,
            log: Log::Hashing { commands: Vec::new() },
            on_disk: OnDisk::Unknown,
            gate: Gate::new(),
            claim: ClaimSlot::default(),
            off: None,
        }
    }

    /// The journal, reading a saved journal under `limit`.
    #[must_use]
    pub fn with_limit(self, limit: ByteLimit) -> Self {
        Self { limit, ..self }
    }

    /// The journal's file, once the inputs are hashed.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match &self.log {
            Log::Ready { path, .. } => Some(path),
            Log::Hashing { .. } => None,
        }
    }

    /// Why the session keeps no journal: none while it keeps one.
    #[must_use]
    pub fn off(&self) -> Option<Off> {
        self.off
    }

    pub fn record(&mut self, command: C) {
        if self.off.is_some() {
            return;
        }
        match &mut self.log {
            Log::Hashing { commands } | Log::Ready { commands, .. } => {
                commands.push(Arc::new(command));
            }
        }
    }

    /// Name the file from `hashes` and move the waiting commands into the journal, for a
    /// document that started from `start`; claim the file unless the hash did. Returns
    /// whether the inputs were still hashing.
    pub fn hashed(&mut self, hashes: InputHashes, start: Start) -> bool {
        let Log::Hashing { commands } = &mut self.log else {
            return false;
        };
        let commands = std::mem::take(commands);
        let header = Journal::empty(hashes, start);
        let path = self.dir.join(header.file_name(self.name.as_deref()));
        self.off = claim_in(&self.claim, &path);
        self.log = Log::Ready { path, header: Arc::new(header), commands };
        if self.off.is_some() {
            self.drop_commands();
        }
        true
    }

    fn len(&self) -> usize {
        match &self.log {
            Log::Hashing { commands } | Log::Ready { commands, .. } => commands.len(),
        }
    }

    /// The file lacks commands.
    fn behind(&self) -> bool {
        let len = self.len();
        len > 0 && self.on_disk != OnDisk::Commands(len)
    }

    /// The next write and the number of commands the file holds after it: none while the
    /// inputs hash or when the file is up to date.
    #[must_use]
    pub fn next_write(&self) -> Option<(Write<C>, usize)> {
        let Log::Ready { path, header, commands } = &self.log else {
            return None;
        };
        if self.off.is_some() || !self.behind() {
            return None;
        }
        let (mode, from) = match self.on_disk {
            OnDisk::Commands(from) => (WriteMode::Append, from),
            OnDisk::Unknown => (WriteMode::Whole, 0),
            OnDisk::Removing | OnDisk::Offered => return None,
        };
        let write = Write {
            path: path.clone(),
            mode,
            header: Arc::clone(header),
            commands: commands[from..].to_vec(),
            limit: self.limit,
            gate: self.gate.clone(),
        };
        Some((write, commands.len()))
    }

    /// Take the result of a write in `mode` that leaves the file with `upto` commands.
    /// Returns whether the file still lacks commands a write should carry now.
    pub fn written(&mut self, mode: WriteMode, upto: usize, result: io::Result<Written>) -> bool {
        match result {
            Ok(Written::Done) => {
                self.on_disk = OnDisk::Commands(upto);
                true
            }
            Ok(Written::Skipped) => false,
            Ok(Written::Full) => {
                self.stop_full();
                false
            }
            Err(error) => {
                self.on_disk = OnDisk::Unknown;
                let path = self.path().map(|path| path.display().to_string());
                if mode == WriteMode::Append {
                    tracing::warn!(%error, ?path, "cannot append to the journal; writing it whole");
                    true
                } else {
                    tracing::warn!(%error, ?path, "cannot write the journal");
                    // Only commands that came during the failed write try again.
                    self.len() > upto
                }
            }
        }
    }

    /// Write the journal now, on this thread, after any operation running, hashing the inputs
    /// with `hashes` if they are still hashing: a save starts or the session ends. `start` is
    /// the document's. A crashed session's journal that no one has offered yet stays for its
    /// offer ([`Recovery::awaits_offer`]).
    pub fn flush(&mut self, hashes: impl FnOnce() -> InputHashes, start: Start) {
        if matches!(self.log, Log::Hashing { .. })
            && self.hashed(hashes(), start)
            && self.saved().is_some()
        {
            self.on_disk = OnDisk::Offered;
        }
        self.flush_hashed();
    }

    /// [`Recovery::flush`] once the inputs are hashed; before, nothing. While an offer is open,
    /// the crashed session's journal stays and this session's commands wait for the answer.
    pub fn flush_hashed(&mut self) {
        if self.on_disk == OnDisk::Offered {
            return;
        }
        // The file holds every command this session wrote, and no write is in flight: each
        // write's result is taken before the next starts.
        if self.on_disk == OnDisk::Commands(self.len()) {
            return;
        }
        self.retire();
        let Some((write, upto)) = self.next_write() else {
            return;
        };
        match write.run() {
            Ok(Written::Done) => self.on_disk = OnDisk::Commands(upto),
            Ok(Written::Skipped) => {}
            Ok(Written::Full) => self.stop_full(),
            Err(error) => {
                tracing::warn!(%error, path = %write.path.display(), "cannot write the journal");
            }
        }
    }

    /// End the writes so far and return the removal of the file, which runs after any write
    /// running; none before the inputs are hashed, when this session has written no file, and
    /// none when it keeps no journal. No write starts until [`Recovery::removed`] takes the
    /// removal's result.
    pub fn discard(&mut self) -> Option<Removal> {
        self.retire();
        if self.off.is_some() {
            return None;
        }
        let path = self.path()?.to_owned();
        self.on_disk = OnDisk::Removing;
        Some(Removal { path, gate: self.gate.clone() })
    }

    /// Discard the journal on this thread, as the session ends.
    pub fn remove(&mut self) {
        if let Some(removal) = self.discard()
            && let Err(error) = removal.run()
        {
            // The next session for these inputs offers it, and the owner can start over.
            let path = removal.path.display();
            tracing::warn!(%error, %path, "cannot remove the journal");
        }
    }

    /// Take the result of the removal [`Recovery::discard`] gave. Returns whether the file
    /// lacks commands a write should carry now.
    pub fn removed(&mut self, result: io::Result<Written>) -> bool {
        if let Err(error) = result {
            // The next write replaces the file whole, so it holds no stale commands.
            let path = self.path().map(|path| path.display().to_string());
            tracing::warn!(%error, ?path, "cannot remove the journal");
        }
        if self.on_disk == OnDisk::Removing {
            self.on_disk = OnDisk::Unknown;
        }
        self.behind()
    }

    /// Where this session's journal goes once the inputs hash, for a thread of its own.
    #[must_use]
    pub fn locator(&self) -> Locator {
        Locator {
            dir: self.dir.clone(),
            name: self.name.clone(),
            limit: self.limit,
            claim: Arc::clone(&self.claim),
        }
    }

    /// The journal a crashed session left for these inputs, if it has this format and holds
    /// commands.
    #[must_use]
    pub fn saved(&self) -> Option<Journal<C>> {
        if self.off.is_some() {
            return None;
        }
        read_saved(self.path()?, self.limit)
    }

    /// Whether writes wait for the offer of a crashed session's journal, or for its answer.
    #[must_use]
    pub fn awaits_offer(&self) -> bool {
        self.on_disk == OnDisk::Offered
    }

    /// Offer `saved`, the journal a crashed session left, for a restore. Writes wait for the
    /// answer: [`Recovery::restored`], or [`Recovery::discard`] to start over. Without one, no
    /// write waits.
    pub fn offer(&mut self, saved: Option<Journal<C>>) -> Option<Journal<C>> {
        if saved.is_some() {
            self.on_disk = OnDisk::Offered;
        } else if self.awaits_offer() {
            self.on_disk = OnDisk::Unknown;
        }
        saved
    }

    /// Carry on from `journal`, which the session was restored from.
    pub fn restored(&mut self, journal: Journal<C>) {
        // The file may end in a line the crash cut short, so the next write replaces it.
        self.retire();
        // A restore is offered only once the inputs are hashed.
        if let Log::Ready { header, commands, .. } = &mut self.log {
            let mut journal = journal;
            *commands = journal.take_commands().into_iter().map(Arc::new).collect();
            *header = Arc::new(journal);
        }
    }

    /// Leave the offered journal on disk for a later run and keep none for this session: its
    /// restore was refused under settings another run may not share.
    pub fn keep_offered(&mut self) {
        tracing::info!(path = ?self.path(), "the journal stays for a later restore; keeping none");
        self.retire();
        self.off = Some(Off::Kept);
        self.drop_commands();
    }

    /// Keep no journal from here on: it would pass the limit a restore reads under, and the
    /// write that found it so deleted the file.
    fn stop_full(&mut self) {
        let mib = self.limit.mib();
        tracing::warn!(mib, path = ?self.path(), "the journal passes its limit; keeping none");
        self.off = Some(Off::Full { mib });
        self.drop_commands();
    }

    /// Free the commands of a session that keeps no journal.
    fn drop_commands(&mut self) {
        match &mut self.log {
            Log::Hashing { commands } | Log::Ready { commands, .. } => *commands = Vec::new(),
        }
    }

    /// End the writes so far without waiting: one running ends before any later one starts,
    /// the rest skip, and the next one writes whole. The front end cancels its tasks first.
    fn retire(&mut self) {
        self.gate.close();
        self.gate = self.gate.next();
        self.on_disk = OnDisk::Unknown;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use merge_core::document::{Labels, MergeDocument, MergeOptions};
    use merge_core::edit::{EditBatch, TextPatch};
    use merge_core::index::RegionIx;
    use merge_core::journal::{JOURNAL_VERSION, input_hashes};
    use merge_core::merge3::Inputs;
    use merge_core::testing::three;
    use std::sync::{Barrier, TryLockError};

    const DAY: Duration = Duration::from_secs(SECONDS_PER_DAY);

    /// A fixed clock, well after the epoch.
    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 20_000 * DAY
    }

    fn file_written_at(path: &Path, modified: SystemTime) {
        let file = std::fs::File::create(path).expect("created");
        file.set_modified(modified).expect("set");
    }

    #[test]
    fn prune_deletes_a_journal_older_than_thirty_days() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("old.jsonl");
        file_written_at(&path, now() - 30 * DAY - Duration::from_secs(1));
        prune(dir.path(), now());
        assert!(!path.exists());
    }

    #[test]
    fn prune_keeps_a_journal_of_exactly_thirty_days() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("edge.jsonl");
        file_written_at(&path, now() - 30 * DAY);
        prune(dir.path(), now());
        assert!(path.exists());
    }

    #[test]
    fn prune_keeps_a_journal_written_in_the_future() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("skewed.jsonl");
        file_written_at(&path, now() + DAY);
        prune(dir.path(), now());
        assert!(path.exists());
    }

    #[test]
    fn prune_keeps_what_is_not_a_journal_and_deletes_the_rest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let old = now() - 31 * DAY;
        let other = dir.path().join("notes.txt");
        file_written_at(&other, old);
        let directory = dir.path().join("directory.jsonl");
        std::fs::create_dir(&directory).expect("created");
        let journal = dir.path().join("old.jsonl");
        file_written_at(&journal, old);
        prune(dir.path(), now());
        assert!(other.exists());
        assert!(directory.exists());
        assert!(!journal.exists());
    }

    #[cfg(unix)]
    #[test]
    fn prune_goes_on_past_what_it_cannot_delete() {
        let dir = tempfile::tempdir().expect("tempdir");
        let old = now() - 31 * DAY;
        let directory = dir.path().join("a-directory.jsonl");
        std::fs::create_dir(&directory).expect("created");
        std::fs::File::open(&directory).expect("opened").set_modified(old).expect("set");
        let journal = dir.path().join("old.jsonl");
        file_written_at(&journal, old);
        prune(dir.path(), now());
        assert!(directory.exists());
        assert!(!journal.exists());
    }

    #[test]
    fn prune_of_a_missing_directory_makes_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("journal");
        prune(&missing, now());
        assert!(!missing.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_whole_write_keeps_the_journal_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("j.jsonl");
        std::fs::write(&path, b"h\n").expect("written");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("set");
        write(path.clone(), 0..1, WriteMode::Whole, &Gate::new()).run().expect("written");
        let mode = std::fs::metadata(&path).expect("exists").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    /// A write of `regions` [`clear`] commands, after the header for a whole write.
    fn write(
        path: PathBuf,
        regions: std::ops::Range<usize>,
        mode: WriteMode,
        gate: &Gate,
    ) -> Write {
        Write {
            path,
            mode,
            header: Arc::new(Journal::with_hashes(hashes(), start())),
            commands: regions.map(|region| Arc::new(clear(RegionIx::new(region)))).collect(),
            limit: ByteLimit::DEFAULT,
            gate: gate.clone(),
        }
    }

    /// The header line, then a line for each of `regions` [`clear`] commands.
    fn lines(regions: std::ops::Range<usize>) -> Vec<u8> {
        let mut journal = Journal::with_hashes(hashes(), start());
        regions.for_each(|region| journal.record(clear(RegionIx::new(region))));
        journal.to_lines().expect("serialises")
    }

    #[test]
    fn a_whole_write_makes_the_directory_and_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("journal").join("j.jsonl");
        let done = write(path.clone(), 0..2, WriteMode::Whole, &Gate::new()).run();
        assert_eq!(done.expect("written"), Written::Done);
        assert_eq!(std::fs::read(&path).expect("readable"), lines(0..2));
    }

    #[test]
    fn an_append_adds_to_the_end() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("j.jsonl");
        std::fs::write(&path, lines(0..1)).expect("written");
        let done = write(path.clone(), 1..3, WriteMode::Append, &Gate::new()).run();
        assert_eq!(done.expect("appended"), Written::Done);
        assert_eq!(std::fs::read(&path).expect("readable"), lines(0..3));
    }

    #[test]
    fn an_append_to_a_missing_file_fails_and_makes_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("j.jsonl");
        let error = write(path.clone(), 0..1, WriteMode::Append, &Gate::new())
            .run()
            .expect_err("no file to append to");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!path.exists());
    }

    #[test]
    fn a_closed_gate_skips_every_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("j.jsonl");
        std::fs::write(&path, b"h\n").expect("written");
        let gate = Gate::new();
        let whole = write(path.clone(), 0..1, WriteMode::Whole, &gate);
        let append = write(path.clone(), 0..1, WriteMode::Append, &gate);
        gate.close();
        assert_eq!(whole.run().expect("no error"), Written::Skipped);
        assert_eq!(append.run().expect("no error"), Written::Skipped);
        assert_eq!(std::fs::read(&path).expect("readable"), b"h\n");
    }

    #[test]
    fn closing_one_gate_leaves_a_new_one_open() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("j.jsonl");
        Gate::new().close();
        let done = write(path.clone(), 0..1, WriteMode::Whole, &Gate::new()).run();
        assert_eq!(done.expect("written"), Written::Done);
    }

    // `Recovery`: the session's journal and its writes.

    fn inputs() -> Inputs {
        three("b\n", "l\n", "r\n")
    }

    fn hashes() -> InputHashes {
        input_hashes(&inputs())
    }

    /// How [`inputs`] start with the default options.
    fn start() -> Start {
        MergeDocument::new(inputs(), MergeOptions::default(), Labels::none())
            .expect("no labels")
            .start()
    }

    fn clear(region: RegionIx) -> Command {
        Command::Clear { region }
    }

    /// A journal in `dir`, its inputs hashed, holding `commands`.
    fn ready(dir: &Path, commands: usize) -> Recovery {
        let mut recovery = Recovery::new(dir.to_owned(), None);
        recovery.hashed(hashes(), start());
        (0..commands).for_each(|region| recovery.record(clear(RegionIx::new(region))));
        recovery
    }

    fn file_commands(recovery: &Recovery) -> Vec<Command> {
        let path = recovery.path().expect("hashed");
        let bytes = std::fs::read(path).expect("readable");
        Journal::parse(&bytes).expect("parses").commands().to_vec()
    }

    /// Run the next write and report it, as the window does.
    fn write_next(recovery: &mut Recovery) -> bool {
        let (write, upto) = recovery.next_write().expect("a write");
        let result = write.run();
        recovery.written(write.mode, upto, result)
    }

    #[test]
    fn commands_wait_for_the_hash_and_then_write_whole() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = Recovery::new(dir.path().to_owned(), None);
        recovery.record(clear(RegionIx::new(0)));
        recovery.record(clear(RegionIx::new(1)));
        assert!(recovery.next_write().is_none());
        assert!(recovery.path().is_none());
        assert!(recovery.hashed(hashes(), start()));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 2));
        let file = Journal::with_hashes(hashes(), start()).file_name(None);
        assert_eq!(write.path, dir.path().join(file));
        assert_eq!(write.run().expect("written"), Written::Done);
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(0)), clear(RegionIx::new(1))]);
    }

    #[test]
    fn the_journal_name_names_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let name = PathBuf::from("/repo/a.txt");
        let mut recovery = Recovery::new(dir.path().to_owned(), Some(name.clone()));
        recovery.hashed(hashes(), start());
        let file = Journal::with_hashes(hashes(), start()).file_name(Some(&name));
        assert_eq!(recovery.path(), Some(dir.path().join(file).as_path()));
    }

    #[test]
    fn a_second_hash_changes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        let other = input_hashes(&three("x\n", "y\n", "z\n"));
        assert!(!recovery.hashed(other, start()));
        let file = Journal::with_hashes(hashes(), start()).file_name(None);
        assert_eq!(recovery.path(), Some(dir.path().join(file).as_path()));
        assert_eq!(recovery.next_write().expect("a write").1, 1);
    }

    #[test]
    fn a_journal_up_to_date_has_no_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 0);
        assert!(recovery.next_write().is_none());
        recovery.record(clear(RegionIx::new(0)));
        assert!(write_next(&mut recovery));
        assert!(recovery.next_write().is_none());
    }

    #[test]
    fn after_a_write_the_next_appends_only_the_new_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 2);
        assert!(write_next(&mut recovery));
        recovery.record(clear(RegionIx::new(2)));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Append, 3));
        let path = recovery.path().expect("hashed").to_owned();
        recovery.written(write.mode, upto, write.run());
        assert_eq!(std::fs::read(&path).expect("readable"), lines(0..3));
    }

    #[test]
    fn a_failed_append_writes_whole_next() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        recovery.record(clear(RegionIx::new(1)));
        let failed = Err(io::Error::from(io::ErrorKind::NotFound));
        assert!(recovery.written(WriteMode::Append, 2, failed));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 2));
    }

    #[test]
    fn a_failed_whole_write_tries_again_only_for_newer_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 2);
        let failed = || Err(io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(!recovery.written(WriteMode::Whole, 2, failed()));
        recovery.record(clear(RegionIx::new(2)));
        assert!(recovery.written(WriteMode::Whole, 2, failed()));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 3));
    }

    #[test]
    fn a_skipped_write_leaves_the_next_whole() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(!recovery.written(WriteMode::Whole, 1, Ok(Written::Skipped)));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 1));
    }

    #[test]
    fn flush_while_hashing_hashes_and_writes_whole() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = Recovery::new(dir.path().to_owned(), None);
        recovery.record(clear(RegionIx::new(0)));
        recovery.flush(hashes, start());
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(0))]);
        assert!(recovery.next_write().is_none());
    }

    #[test]
    fn a_flush_while_hashing_keeps_a_crashed_journal_for_the_offer() {
        let dir = tempfile::tempdir().expect("tempdir");
        crashed(dir.path(), 2);
        let mut recovery = Recovery::new(dir.path().to_owned(), None);
        recovery.record(clear(RegionIx::new(5)));
        recovery.flush(hashes, start());
        assert_eq!(file_commands(&recovery).len(), 2, "the crashed session's");
        assert!(recovery.awaits_offer());
        assert_eq!(offer_saved(&mut recovery).expect("a journal to offer").commands().len(), 2);
        assert!(discard_now(&mut recovery), "start over: the new command waits");
        recovery.flush(hashes, start());
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(5))]);
    }

    #[test]
    fn a_crashed_journal_gone_before_its_offer_holds_no_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = crashed(dir.path(), 2);
        let mut recovery = Recovery::new(dir.path().to_owned(), None);
        recovery.record(clear(RegionIx::new(5)));
        recovery.flush(hashes, start());
        std::fs::remove_file(path).expect("pruned");
        assert!(offer_saved(&mut recovery).is_none());
        assert_eq!(recovery.next_write().expect("a write").1, 1);
    }

    #[test]
    fn flush_rewrites_the_file_whole_and_skips_writes_taken_before() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        recovery.record(clear(RegionIx::new(1)));
        let (stale, _) = recovery.next_write().expect("a write");
        std::fs::write(recovery.path().expect("hashed"), b"cut short").expect("written");
        recovery.flush(hashes, start());
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(0)), clear(RegionIx::new(1))]);
        assert_eq!(stale.run().expect("no error"), Written::Skipped);
    }

    /// Discard the journal and run its removal, as the window does.
    fn discard_now(recovery: &mut Recovery) -> bool {
        let removal = recovery.discard().expect("a named journal");
        let result = removal.run();
        recovery.removed(result)
    }

    #[test]
    fn discard_removes_the_file_and_the_next_write_is_whole() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        let path = recovery.path().expect("hashed").to_owned();
        assert!(discard_now(&mut recovery), "the file lacks the command");
        assert!(!path.exists());
        recovery.record(clear(RegionIx::new(1)));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 2));
    }

    #[test]
    fn discard_before_the_hash_and_of_a_missing_file_removes_nothing_else() {
        let dir = tempfile::tempdir().expect("tempdir");
        let other = dir.path().join("other.jsonl");
        std::fs::write(&other, b"h\n").expect("written");
        assert!(Recovery::new(dir.path().to_owned(), None).discard().is_none());
        let removal = ready(dir.path(), 1).discard().expect("a named journal");
        assert_eq!(removal.run().expect("no error"), Written::Done);
        assert!(other.exists());
        assert_eq!(std::fs::read_dir(dir.path()).expect("listed").count(), 1);
    }

    #[test]
    fn no_write_starts_until_the_removal_ends() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        let removal = recovery.discard().expect("a named journal");
        recovery.record(clear(RegionIx::new(1)));
        assert!(recovery.next_write().is_none(), "the removal would delete it");
        assert!(recovery.removed(removal.run()));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 2));
        assert!(recovery.written(write.mode, upto, write.run()));
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(0)), clear(RegionIx::new(1))]);
    }

    #[test]
    fn a_removal_without_new_commands_starts_no_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        let removal = recovery.discard().expect("a named journal");
        assert!(recovery.removed(removal.run()), "the file lacks the command it held");
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 1));
        let other = tempfile::tempdir().expect("tempdir");
        let mut empty = ready(other.path(), 0);
        let removal = empty.discard().expect("a named journal");
        assert!(!empty.removed(removal.run()), "no commands to write");
        assert!(empty.next_write().is_none());
    }

    #[test]
    fn a_failed_removal_lets_the_next_write_replace_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        let _removal = recovery.discard().expect("a named journal");
        recovery.record(clear(RegionIx::new(1)));
        let failed = Err(io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(recovery.removed(failed));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 2));
    }

    #[test]
    fn a_removal_taken_before_a_flush_skips_and_keeps_the_flushed_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        let removal = recovery.discard().expect("a named journal");
        recovery.record(clear(RegionIx::new(1)));
        recovery.flush(hashes, start());
        assert_eq!(removal.run().expect("no error"), Written::Skipped);
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(0)), clear(RegionIx::new(1))]);
    }

    /// Hold the lock that orders the journal's file operations on another thread, as a
    /// running write does, while `during` runs on this one.
    fn while_a_write_runs<T: Send>(gate: &Gate, during: impl FnOnce() -> T + Send) -> T {
        let held = Barrier::new(2);
        let release = Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _running = gate.order.lock().expect("not poisoned");
                held.wait();
                release.wait();
            });
            held.wait();
            let result = during();
            release.wait();
            result
        })
    }

    #[test]
    fn retiring_does_not_wait_for_a_running_write() {
        // A retire that waited would deadlock here, and nextest would end the test.
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        let gate = recovery.gate.clone();
        let next = while_a_write_runs(&gate, || {
            let removal = recovery.discard().expect("a named journal");
            recovery.restored(Journal::with_hashes(hashes(), start()));
            removal
        });
        assert_eq!(next.run().expect("no error"), Written::Skipped, "restored retired it");
    }

    #[test]
    fn a_write_of_the_next_journal_waits_for_a_running_write() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        let running = recovery.gate.clone();
        let (next, removal) = while_a_write_runs(&running, || {
            let removal = recovery.discard().expect("a named journal");
            let next = recovery.gate.clone();
            let blocked = matches!(next.order.try_lock(), Err(TryLockError::WouldBlock));
            (blocked, matches!(removal.gate.order.try_lock(), Err(TryLockError::WouldBlock)))
        });
        assert!(next, "a later write runs after the running one");
        assert!(removal, "the removal runs after the running write");
    }

    #[test]
    fn saved_reads_the_journal_a_crash_left() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut crashed = ready(dir.path(), 2);
        assert!(write_next(&mut crashed));
        let path = crashed.path().expect("hashed").to_owned();
        // The crash ends the session, which frees its claim.
        drop(crashed);
        let mut bytes = std::fs::read(&path).expect("readable");
        bytes.extend_from_slice(b"{\"Clear\":");
        std::fs::write(&path, bytes).expect("written");
        let saved = ready(dir.path(), 0).saved().expect("a journal");
        assert_eq!(saved.commands(), [clear(RegionIx::new(0)), clear(RegionIx::new(1))]);
    }

    #[test]
    fn saved_reads_the_journal_under_the_recoverys_limit() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut crashed = ready(dir.path(), 0);
        let paste =
            Command::Edit(EditBatch(vec![TextPatch { range: 0..0, text: "x".repeat(MIB) }]));
        crashed.record(paste.clone());
        assert!(write_next(&mut crashed));
        drop(crashed);
        let reader = |mib| {
            let mut recovery = Recovery::new(dir.path().to_owned(), None)
                .with_limit(ByteLimit::from_mib(mib).expect("a limit"));
            recovery.hashed(hashes(), start());
            recovery.saved()
        };
        assert!(reader(1).is_none(), "the journal holds more than 1 MiB");
        assert_eq!(reader(2).expect("a journal").commands(), [paste]);
    }

    const MIB: usize = 1024 * 1024;

    /// An edit that inserts `len` bytes at the start.
    fn paste(len: usize) -> Command {
        Command::Edit(EditBatch(vec![TextPatch { range: 0..0, text: "x".repeat(len) }]))
    }

    /// A journal in `dir` that reads and writes under 1 MiB, its inputs hashed.
    fn limited(dir: &Path) -> Recovery {
        let limit = ByteLimit::from_mib(1).expect("a limit");
        let mut recovery = Recovery::new(dir.to_owned(), None).with_limit(limit);
        recovery.hashed(hashes(), start());
        recovery
    }

    /// The length of a paste that brings a journal of [`paste`]s to `total` bytes, given
    /// that it holds `before` bytes.
    fn paste_to(total: usize, before: usize) -> usize {
        let empty = paste(0);
        let mut journal = Journal::with_hashes(hashes(), start());
        journal.record(empty);
        let line = journal.lines_from(0).expect("serialises").len();
        total - before - line
    }

    #[test]
    fn a_journal_of_exactly_its_limit_is_written_and_read_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = limited(dir.path());
        let header = Journal::with_hashes(hashes(), start()).to_lines().expect("serialises").len();
        let fill = paste(paste_to(MIB, header));
        recovery.record(fill.clone());
        assert!(write_next(&mut recovery));
        let path = recovery.path().expect("hashed").to_owned();
        assert_eq!(std::fs::metadata(&path).expect("written").len(), MIB as u64);
        assert_eq!(recovery.off(), None);
        drop(recovery);
        assert_eq!(limited(dir.path()).saved().expect("offered").commands(), [fill]);
    }

    /// The bytes [`Command::Undo`] adds to a journal.
    fn undo_line() -> usize {
        let mut journal = Journal::with_hashes(hashes(), start());
        journal.record(Command::Undo);
        journal.lines_from(0).expect("serialises").len()
    }

    #[test]
    fn an_append_to_exactly_the_limit_is_written() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = limited(dir.path());
        let header = Journal::with_hashes(hashes(), start()).to_lines().expect("serialises").len();
        recovery.record(paste(paste_to(MIB - undo_line(), header)));
        assert!(write_next(&mut recovery));
        recovery.record(Command::Undo);
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!(write.mode, WriteMode::Append);
        let result = write.run();
        assert_eq!(result.as_ref().expect("no error"), &Written::Done);
        recovery.written(write.mode, upto, result);
        let path = recovery.path().expect("hashed").to_owned();
        assert_eq!(std::fs::metadata(&path).expect("written").len(), MIB as u64);
        assert_eq!(recovery.off(), None);
    }

    #[test]
    fn an_append_one_byte_past_the_limit_ends_the_journal() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = limited(dir.path());
        let header = Journal::with_hashes(hashes(), start()).to_lines().expect("serialises").len();
        recovery.record(paste(paste_to(MIB + 1 - undo_line(), header)));
        assert!(write_next(&mut recovery));
        recovery.record(Command::Undo);
        let (write, _) = recovery.next_write().expect("a write");
        assert_eq!(write.run().expect("no error"), Written::Full);
    }

    #[test]
    fn an_append_past_the_limit_deletes_the_journal_and_ends_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = limited(dir.path());
        let header = Journal::with_hashes(hashes(), start()).to_lines().expect("serialises").len();
        recovery.record(paste(paste_to(MIB - 1, header)));
        assert!(write_next(&mut recovery));
        let path = recovery.path().expect("hashed").to_owned();
        recovery.record(Command::Undo);
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!(write.mode, WriteMode::Append);
        let result = write.run();
        assert_eq!(result.as_ref().expect("no error"), &Written::Full);
        assert!(!recovery.written(write.mode, upto, result));
        assert!(!path.exists(), "a journal that cannot be read back is no recovery");
        assert_eq!(recovery.off(), Some(Off::Full { mib: 1 }));
        recovery.record(clear(RegionIx::new(0)));
        assert!(recovery.next_write().is_none());
        assert!(recovery.discard().is_none());
    }

    #[test]
    fn a_whole_write_past_the_limit_deletes_the_journal_it_replaces() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = limited(dir.path());
        let path = recovery.path().expect("hashed").to_owned();
        std::fs::write(&path, b"an older journal\n").expect("written");
        let header = Journal::with_hashes(hashes(), start()).to_lines().expect("serialises").len();
        recovery.record(paste(paste_to(MIB + 1, header)));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!(write.mode, WriteMode::Whole);
        let result = write.run();
        assert_eq!(result.as_ref().expect("no error"), &Written::Full);
        assert!(!recovery.written(write.mode, upto, result));
        assert!(!path.exists());
        assert_eq!(recovery.off(), Some(Off::Full { mib: 1 }));
    }

    #[test]
    fn a_flush_past_the_limit_deletes_the_journal_and_ends_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = limited(dir.path());
        recovery.record(clear(RegionIx::new(0)));
        assert!(write_next(&mut recovery));
        let path = recovery.path().expect("hashed").to_owned();
        recovery.record(paste(MIB));
        recovery.flush(hashes, start());
        assert!(!path.exists());
        assert_eq!(recovery.off(), Some(Off::Full { mib: 1 }));
    }

    #[test]
    fn saved_offers_nothing_unless_a_current_journal_holds_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(Recovery::new(dir.path().to_owned(), None).saved().is_none());
        let recovery = ready(dir.path(), 0);
        assert!(recovery.saved().is_none(), "no file");
        let path = recovery.path().expect("hashed").to_owned();
        let empty = Journal::with_hashes(hashes(), start());
        let header = empty.to_lines().expect("serialises");
        std::fs::write(&path, &header).expect("written");
        assert!(recovery.saved().is_none(), "no commands");
        std::fs::write(&path, b"not json\n").expect("written");
        assert!(recovery.saved().is_none(), "does not parse");
        let mut full = empty;
        full.record(clear(RegionIx::new(0)));
        let current = format!("\"version\":{JOURNAL_VERSION}");
        let old = String::from_utf8(full.to_lines().expect("serialises")).expect("utf-8").replacen(
            &current,
            "\"version\":1",
            1,
        );
        assert_ne!(old.as_bytes(), full.to_lines().expect("serialises"));
        std::fs::write(&path, old).expect("written");
        assert!(recovery.saved().is_none(), "another format");
    }

    /// A crashed session's journal of `commands` commands in `dir`, for [`ready`]'s inputs.
    fn crashed(dir: &Path, commands: usize) -> PathBuf {
        let mut crashed = ready(dir, commands);
        assert!(write_next(&mut crashed));
        crashed.path().expect("hashed").to_owned()
    }

    /// Read the saved journal, as the background does, and offer it.
    fn offer_saved(recovery: &mut Recovery) -> Option<Journal> {
        let saved = recovery.saved();
        recovery.offer(saved)
    }

    #[test]
    fn the_locator_reads_the_journal_the_hashed_inputs_name() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = crashed(dir.path(), 2);
        let mut recovery = Recovery::new(dir.path().to_owned(), None);
        let found = recovery.locator().find(&inputs(), &start());
        assert_eq!(found.saved.as_ref().map(|j| j.commands().len()), Some(2));
        assert!(recovery.hashed(found.hashes, start()));
        assert_eq!(recovery.path(), Some(path.as_path()));
    }

    #[test]
    fn the_locator_names_the_journal_by_its_output() {
        let dir = tempfile::tempdir().expect("tempdir");
        crashed(dir.path(), 1);
        let recovery = Recovery::new(dir.path().to_owned(), Some(PathBuf::from("/repo/a.txt")));
        assert!(recovery.locator().find(&inputs(), &start()).saved.is_none(), "another name");
    }

    /// A second session on [`ready`]'s inputs and output, named through its locator as the
    /// window does.
    fn second(dir: &Path) -> (Recovery, Option<Journal>) {
        let mut recovery = Recovery::new(dir.to_owned(), None);
        let found = recovery.locator().find(&inputs(), &start());
        assert!(recovery.hashed(found.hashes, start()));
        (recovery, found.saved)
    }

    #[test]
    fn a_second_session_on_a_journal_in_use_neither_offers_nor_writes_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut first = ready(dir.path(), 1);
        assert!(write_next(&mut first));
        let (mut second, saved) = second(dir.path());
        assert!(saved.is_none(), "the first session's journal is no crash");
        assert_eq!(second.off(), Some(Off::Shared));
        assert_eq!(first.off(), None);
        second.record(clear(RegionIx::new(7)));
        assert!(second.next_write().is_none());
        assert!(second.discard().is_none(), "the first session's journal stays");
        second.flush(hashes, start());
        assert_eq!(file_commands(&first), [clear(RegionIx::new(0))]);
        first.record(clear(RegionIx::new(1)));
        assert!(write_next(&mut first));
        assert_eq!(file_commands(&first), [clear(RegionIx::new(0)), clear(RegionIx::new(1))]);
    }

    #[test]
    fn a_second_session_ending_while_hashing_leaves_the_journal_in_use() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut first = ready(dir.path(), 1);
        assert!(write_next(&mut first));
        let mut second = Recovery::new(dir.path().to_owned(), None);
        second.record(clear(RegionIx::new(7)));
        second.flush(hashes, start());
        assert_eq!(second.off(), Some(Off::Shared));
        assert_eq!(file_commands(&first), [clear(RegionIx::new(0))]);
    }

    #[test]
    fn a_journal_is_offered_once_the_session_holding_it_ends() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut first = ready(dir.path(), 1);
        assert!(write_next(&mut first));
        drop(first);
        let (second, saved) = second(dir.path());
        assert_eq!(second.off(), None);
        assert_eq!(saved.expect("offered").commands(), [clear(RegionIx::new(0))]);
    }

    #[test]
    fn an_ended_session_leaves_only_its_journal() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut first = ready(dir.path(), 1);
        assert!(write_next(&mut first));
        let journal = first.path().expect("hashed").to_owned();
        drop(first);
        let left: Vec<_> = std::fs::read_dir(dir.path())
            .expect("listed")
            .map(|entry| entry.expect("an entry").path())
            .collect();
        assert_eq!(left, [journal]);
    }

    #[test]
    fn a_session_ending_before_its_hash_lands_keeps_the_claim_the_hash_took() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = Recovery::new(dir.path().to_owned(), None);
        recovery.record(clear(RegionIx::new(0)));
        // The background hash claims the journal, and the session ends before it lands.
        let found = recovery.locator().find(&inputs(), &start());
        recovery.flush(hashes, start());
        assert_eq!(recovery.off(), None);
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(0))]);
        assert!(!recovery.hashed(found.hashes, start()));
    }

    #[test]
    fn a_session_that_cannot_lock_its_journal_keeps_none() {
        let dir = tempfile::tempdir().expect("tempdir");
        // A file where the journal directory goes: no lock file can be made.
        let blocked = dir.path().join("journal");
        std::fs::write(&blocked, b"").expect("written");
        let mut recovery = Recovery::new(blocked.clone(), None);
        let found = recovery.locator().find(&inputs(), &start());
        assert!(found.saved.is_none());
        assert!(recovery.hashed(found.hashes, start()));
        assert_eq!(recovery.off(), Some(Off::Unlocked));
        recovery.record(clear(RegionIx::new(0)));
        assert!(recovery.next_write().is_none());
        assert!(recovery.discard().is_none());
    }

    #[test]
    fn prune_leaves_a_lock_claimed_again_after_it_opened_the_old_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join(format!("j.{LOCK_EXTENSION}"));
        std::fs::write(&path, b"").expect("written");
        // Prune opens the old lock; its owner then deletes it, and a new session claims one.
        let stale = File::options().write(true).open(&path).expect("opened");
        std::fs::remove_file(&path).expect("deleted");
        let claimed = lock(&path).expect("locks").expect("free");
        remove_free_lock(&path, stale).expect("no error");
        assert!(path.exists(), "the new session's lock stays");
        drop(claimed);
    }

    #[test]
    fn prune_deletes_an_old_lock_no_session_holds_and_keeps_a_held_one() {
        let dir = tempfile::tempdir().expect("tempdir");
        let held = ready(dir.path(), 0);
        let held_lock = held.path().expect("hashed").with_extension(LOCK_EXTENSION);
        let old = now() - 31 * DAY;
        std::fs::File::options()
            .write(true)
            .open(&held_lock)
            .expect("claimed")
            .set_modified(old)
            .expect("set");
        let stale = dir.path().join(format!("crashed.{LOCK_EXTENSION}"));
        file_written_at(&stale, old);
        prune(dir.path(), now());
        assert!(!stale.exists());
        assert!(held_lock.exists());
        assert_eq!(held.off(), None);
    }

    #[test]
    fn prune_keeps_a_journal_written_between_its_age_check_and_its_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        let journal = dir.path().join(format!("j.{JOURNAL_EXTENSION}"));
        // Prune found the journal old; its owner then wrote it and ended, freeing the lock.
        file_written_at(&journal, now());
        remove_free_journal(&journal, now()).expect("no error");
        assert!(journal.exists());
    }

    #[test]
    fn prune_deletes_an_old_journal_without_a_lock_and_leaves_it_free_to_claim() {
        let dir = tempfile::tempdir().expect("tempdir");
        let recovery = ready(dir.path(), 0);
        let journal = recovery.path().expect("hashed").to_owned();
        drop(recovery);
        let lock = journal.with_extension(LOCK_EXTENSION);
        assert!(!lock.exists(), "an ended session leaves no lock file");
        file_written_at(&journal, now() - 31 * DAY);
        prune(dir.path(), now());
        assert!(!journal.exists());
        assert!(!lock.exists(), "prune leaves no lock file behind");
        assert_eq!(ready(dir.path(), 0).off(), None, "the next session claims the journal");
    }

    #[test]
    fn prune_keeps_an_old_journal_its_session_holds() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut held = ready(dir.path(), 1);
        assert!(write_next(&mut held));
        let journal = held.path().expect("hashed").to_owned();
        let old = now() - 31 * DAY;
        File::options()
            .write(true)
            .open(&journal)
            .expect("written")
            .set_modified(old)
            .expect("set");
        let crashed = dir.path().join(format!("crashed.{JOURNAL_EXTENSION}"));
        file_written_at(&crashed, old);
        file_written_at(&crashed.with_extension(LOCK_EXTENSION), now());
        prune(dir.path(), now());
        assert_eq!(file_commands(&held), [clear(RegionIx::new(0))]);
        assert!(!crashed.exists(), "a free lock leaves its journal to the prune");
    }

    #[test]
    fn flush_of_a_journal_up_to_date_writes_nothing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        let path = recovery.path().expect("hashed").to_owned();
        std::fs::write(&path, b"marker").expect("written");
        recovery.flush(hashes, start());
        assert_eq!(std::fs::read(&path).expect("kept"), b"marker");
    }

    #[test]
    fn an_open_offer_holds_every_write_until_the_answer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = crashed(dir.path(), 2);
        let mut recovery = ready(dir.path(), 0);
        let offered = offer_saved(&mut recovery).expect("a journal to offer");
        assert_eq!(offered.commands().len(), 2);
        recovery.record(clear(RegionIx::new(5)));
        assert!(recovery.next_write().is_none(), "the crashed journal stays");
        assert_eq!(
            Journal::parse(&std::fs::read(&path).expect("kept")).expect("parses").commands().len(),
            2
        );
        assert!(discard_now(&mut recovery), "start over: the new command waits");
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 1));
    }

    #[test]
    fn a_flush_while_the_offer_is_open_keeps_the_crashed_journal() {
        let dir = tempfile::tempdir().expect("tempdir");
        crashed(dir.path(), 2);
        let mut recovery = ready(dir.path(), 0);
        offer_saved(&mut recovery).expect("a journal to offer");
        recovery.record(clear(RegionIx::new(5)));
        recovery.flush(hashes, start());
        assert_eq!(file_commands(&recovery).len(), 2, "the crashed session's");
        assert!(discard_now(&mut recovery), "start over: the new command waits");
        recovery.flush(hashes, start());
        assert_eq!(file_commands(&recovery), [clear(RegionIx::new(5))]);
    }

    #[test]
    fn a_restore_ends_the_hold() {
        let dir = tempfile::tempdir().expect("tempdir");
        crashed(dir.path(), 1);
        let mut recovery = ready(dir.path(), 0);
        let offered = offer_saved(&mut recovery).expect("a journal to offer");
        recovery.restored(offered);
        recovery.record(clear(RegionIx::new(1)));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 2));
    }

    #[test]
    fn without_a_journal_to_offer_nothing_is_held() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 0);
        assert!(offer_saved(&mut recovery).is_none());
        recovery.record(clear(RegionIx::new(0)));
        assert_eq!(recovery.next_write().expect("a write").1, 1);
    }

    #[test]
    fn restored_replaces_the_commands_and_writes_whole_next() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut recovery = ready(dir.path(), 1);
        assert!(write_next(&mut recovery));
        let mut journal = Journal::with_hashes(hashes(), start());
        journal.record(clear(RegionIx::new(5)));
        journal.record(clear(RegionIx::new(6)));
        recovery.restored(journal);
        recovery.record(clear(RegionIx::new(7)));
        let (write, upto) = recovery.next_write().expect("a write");
        assert_eq!((write.mode, upto), (WriteMode::Whole, 3));
        recovery.written(write.mode, upto, write.run());
        assert_eq!(
            file_commands(&recovery),
            [clear(RegionIx::new(5)), clear(RegionIx::new(6)), clear(RegionIx::new(7))]
        );
    }
}
