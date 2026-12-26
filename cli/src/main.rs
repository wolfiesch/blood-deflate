//! gzip's command line on every core. See the README for what differs from GNU gzip.

#![forbid(unsafe_code)]

mod compress;
mod decompress;
mod options;

use compress::Compressor;
use decompress::Decompressor;
use options::{Mode, Options};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, Metadata};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{exit, ExitCode};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tempfile::NamedTempFile;

pub const PROGRAM: &str = "wolf-zip";

/// The output file being written, for the signal handler to remove.
static UNFINISHED: Mutex<Option<PathBuf>> = Mutex::new(None);

pub enum Fail {
    Read(io::Error),
    Write(io::Error),
    Data(&'static str),
}

/// What gzip exits with: errors count for more than warnings.
#[derive(Clone, Copy, PartialEq)]
enum Status {
    Fine = 0,
    Error = 1,
    Warning = 2,
}

struct App {
    options: Options,
    compressor: Compressor,
    status: Status,
    /// The files listed, and their total sizes.
    listed: (usize, u64, u64),
}

fn main() -> ExitCode {
    let options = match options::parse() {
        Ok(options) => options,
        Err(error) => {
            eprintln!("{PROGRAM}: {error}\nTry `{PROGRAM} --help` for more information.");
            return ExitCode::from(Status::Error as u8);
        }
    };
    let handler = ctrlc::set_handler(|| {
        // Keep the lock, so that no other output file is begun or finished.
        let mut unfinished = UNFINISHED.lock().unwrap_or_else(|lock| lock.into_inner());
        if let Some(path) = unfinished.take() {
            let _ = fs::remove_file(path);
        }
        exit(130);
    });
    if let Err(error) = handler {
        eprintln!("{PROGRAM}: cannot handle signals: {error}");
        return ExitCode::from(Status::Error as u8);
    }

    let compressor = Compressor::new(options.level, options.threads, options.block);
    let mut app = App {
        options,
        compressor,
        status: Status::Fine,
        listed: (0, 0, 0),
    };
    for path in std::mem::take(&mut app.options.files) {
        if path.as_os_str() == "-" {
            app.standard_input();
        } else {
            app.path(&path, false);
        }
    }
    if app.listed.0 > 1 {
        print_sizes(app.listed.1, app.listed.2, "(totals)");
    }
    ExitCode::from(app.status as u8)
}

impl App {
    fn error(&mut self, name: &str, message: impl std::fmt::Display) {
        eprintln!("{PROGRAM}: {name}: {message}");
        self.status = Status::Error;
    }

    fn warning(&mut self, name: &str, message: impl std::fmt::Display) {
        if !self.options.quiet {
            eprintln!("{PROGRAM}: {name}: {message}");
        }
        if self.status == Status::Fine {
            self.status = Status::Warning;
        }
    }

    fn standard_input(&mut self) {
        let compress = self.options.mode == Mode::Compress;
        let terminal = if compress {
            io::stdout().is_terminal()
        } else {
            io::stdin().is_terminal()
        };
        if terminal && !self.options.force {
            let what = if compress { "written to" } else { "read from" };
            let message = format!("compressed data not {what} a terminal. Use -f to force it");
            return self.error("stdin", message);
        }
        match standard_files() {
            Ok((input, output)) => {
                if let Some(sizes) = self.convert("stdin", &input, &output, None) {
                    self.report("stdin", sizes, "");
                }
            }
            Err(error) => self.error("stdin", error),
        }
    }

    /// Handles a file or, with -r, a folder. `inside` is for what was found in a folder, where
    /// files that do not apply are skipped without a word.
    fn path(&mut self, path: &Path, inside: bool) {
        let decompress = self.options.mode != Mode::Compress;
        let mut path = path.to_path_buf();
        let mut found = fs::symlink_metadata(&path);
        if decompress && matches!(&found, Err(error) if error.kind() == io::ErrorKind::NotFound) {
            let longer = with_suffix(&path, &self.options.suffix);
            if let Ok(metadata) = fs::symlink_metadata(&longer) {
                path = longer;
                found = Ok(metadata);
            }
        }
        let name = path.display().to_string();
        let found = match found {
            Ok(found) => found,
            Err(error) => return self.error(&name, error),
        };
        if found.is_dir() {
            if self.options.recursive {
                return self.folder(&path);
            }
            return self.warning(&name, "is a directory -- ignored");
        }

        let target = match self.target(&path) {
            Ok(target) => target,
            Err(_) if inside => return,
            // As in gzip, compressing `*` twice is fine.
            Err(message) if !decompress => {
                if !self.options.quiet {
                    eprintln!("{PROGRAM}: {name}: {message}");
                }
                return;
            }
            Err(message) => return self.warning(&name, message),
        };
        if target.is_some() && !self.options.force {
            if found.is_symlink() {
                return self.error(&name, "is a symbolic link -- unchanged");
            }
            if !found.is_file() {
                return self.warning(&name, "is not a regular file -- unchanged");
            }
            let links = system::links(&found);
            if links > 1 {
                let message = format!("has {} other link(s) -- unchanged", links - 1);
                return self.warning(&name, message);
            }
        }
        if let Err(error) = self.file(&path, &name, target) {
            self.error(&name, error);
        }
    }

    fn folder(&mut self, folder: &Path) {
        let list = || -> io::Result<Vec<PathBuf>> {
            fs::read_dir(folder)?
                .map(|entry| Ok(entry?.path()))
                .collect()
        };
        match list() {
            Ok(mut paths) => {
                paths.sort();
                for path in paths {
                    self.path(&path, true);
                }
            }
            Err(error) => self.error(&folder.display().to_string(), error),
        }
    }

    /// The file to write, or none if this writes no files. The error is a reason to skip the file.
    fn target(&self, path: &Path) -> Result<Option<PathBuf>, &'static str> {
        let options = &self.options;
        let name = path.file_name().unwrap_or(path.as_os_str());
        let without = without_suffix(name, &options.suffix);
        match options.mode {
            _ if options.stdout => Ok(None),
            Mode::Test | Mode::List => Ok(None),
            Mode::Compress if without.is_some() && !options.force => {
                Err("already has a compressed suffix -- unchanged")
            }
            Mode::Compress => Ok(Some(with_suffix(path, &options.suffix))),
            Mode::Decompress => match without {
                Some(without) => Ok(Some(path.with_file_name(without))),
                None => Err("unknown suffix -- ignored"),
            },
        }
    }

    /// Converts one file. The error is one with the input itself; others are reported here.
    fn file(&mut self, path: &Path, name: &str, target: Option<PathBuf>) -> io::Result<()> {
        let input = File::open(path)?;
        let metadata = input.metadata()?;
        let Some(mut target) = target else {
            let output = standard(io::stdout())?;
            if self.options.mode == Mode::Compress && !self.options.force && output.is_terminal() {
                self.error(
                    name,
                    "compressed data not written to a terminal. Use -f to force it",
                );
            } else if let Some(sizes) = self.convert(name, &input, &output, Some(&metadata)) {
                self.report(name, sizes, "");
            }
            return Ok(());
        };
        if !metadata.is_file() {
            self.warning(name, "is not a regular file -- unchanged");
            return Ok(());
        }

        // The header can hold another name and time for the output.
        let mut modified = metadata.modified().ok();
        let mut source = None;
        if self.options.mode == Mode::Decompress {
            let opened = match Decompressor::new(&input) {
                Ok(opened) => opened,
                Err(fail) => {
                    self.fail(name, fail);
                    return Ok(());
                }
            };
            if self.options.names == Some(true) {
                if let Some(original) = opened.name().and_then(system::file_name) {
                    target.set_file_name(original);
                }
                if opened.modified() != 0 {
                    let since = Duration::from_secs(opened.modified().into());
                    modified = Some(UNIX_EPOCH + since);
                }
            }
            source = Some(opened);
        }

        let target_name = target.display().to_string();
        let replace = match fs::symlink_metadata(&target) {
            Ok(existing) => {
                if !existing.is_file() {
                    self.error(&target_name, "not a regular file -- unchanged");
                    return Ok(());
                }
                // A restored header name may refer to the input, even with different spelling.
                #[cfg(unix)]
                let same = system::same_file(&metadata, &existing);
                #[cfg(windows)]
                let same = same_file::is_same_file(path, &target)?;
                if same {
                    self.error(name, "input and output are the same file -- unchanged");
                    return Ok(());
                }
                if !self.options.force && !confirm(&target_name) {
                    self.warning(&target_name, "already exists -- not overwritten");
                    return Ok(());
                }
                true
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => {
                self.error(&target_name, error);
                return Ok(());
            }
        };
        let temporary = match create(&target) {
            Ok(file) => file,
            Err(error) => {
                self.error(&target_name, error);
                return Ok(());
            }
        };
        let output = temporary.as_file();
        let sizes = match source {
            Some(source) => self.decompress(name, source, output),
            None => self.convert(name, &input, output, Some(&metadata)),
        };
        let finished = sizes.and_then(|sizes| {
            let finish = || {
                system::copy_owner_and_mode(&metadata, output)?;
                if let Some(modified) = modified {
                    // Not every file system can hold every time.
                    let _ = output.set_times(fs::FileTimes::new().set_modified(modified));
                }
                if self.options.synchronous {
                    output.sync_all()?;
                }
                Ok::<_, io::Error>(sizes)
            };
            let result = finish();
            result.map_err(|error| self.error(&target_name, error)).ok()
        });
        // Publish only a complete file. Never overwrite a target that appeared during conversion.
        let mut unfinished = UNFINISHED.lock().unwrap_or_else(|lock| lock.into_inner());
        let Some(sizes) = finished else {
            drop(temporary);
            *unfinished = None;
            return Ok(());
        };
        let saved = if replace {
            temporary.persist(&target)
        } else {
            temporary.persist_noclobber(&target)
        };
        *unfinished = None;
        drop(unfinished);
        if let Err(error) = saved {
            self.error(&target_name, error.error);
            return Ok(());
        }

        if self.options.keep {
            self.report(name, sizes, &format!(" -- created {target_name}"));
        } else {
            drop(input);
            if let Err(error) = fs::remove_file(path) {
                self.warning(name, format!("could not be removed: {error}"));
            }
            self.report(name, sizes, &format!(" -- replaced with {target_name}"));
        }
        Ok(())
    }

    /// Does what the mode says from `input` to `output`. Returns the original and compressed sizes,
    /// or nothing after reporting an error.
    fn convert(
        &mut self,
        name: &str,
        input: &File,
        output: &File,
        metadata: Option<&Metadata>,
    ) -> Option<(u64, u64)> {
        if self.options.mode != Mode::Compress {
            return match Decompressor::new(input) {
                Ok(source) => self.decompress(name, source, output),
                Err(fail) => {
                    self.fail(name, fail);
                    None
                }
            };
        }
        let (mut original, mut modified) = (None, 0);
        if let Some(metadata) = metadata.filter(|_| self.options.names != Some(false)) {
            original = Path::new(name).file_name().map(system::bytes);
            modified = metadata.modified().map_or(0, seconds);
        }
        match self
            .compressor
            .run(input, output, original.as_deref(), modified)
        {
            Ok(sizes) => Some(sizes),
            Err(fail) => {
                self.fail(name, fail);
                None
            }
        }
    }

    fn decompress(
        &mut self,
        name: &str,
        mut source: Decompressor,
        output: &File,
    ) -> Option<(u64, u64)> {
        let options = &self.options;
        let write = options.mode == Mode::Decompress;
        let result = if !source.is_gzip() && write && options.stdout && options.force {
            source.copy(output)
        } else {
            source.run(write.then_some(output), options.threads)
        };
        if let Err(fail) = result {
            self.fail(name, fail);
            return None;
        }
        if source.garbage() {
            self.warning(name, "decompression OK, trailing garbage ignored");
        }
        let (read, written) = source.totals();
        if self.options.mode == Mode::List {
            if self.listed.0 == 0 && !self.options.quiet {
                println!("         compressed        uncompressed  ratio uncompressed_name");
            }
            let stored = source.name().and_then(system::file_name);
            let shown = match stored.filter(|_| self.options.names == Some(true)) {
                Some(stored) => stored.to_string_lossy().into_owned(),
                None if name == "stdin" => "stdout".into(),
                None => without_suffix(OsStr::new(name), &self.options.suffix)
                    .map_or(name.into(), |name| name.to_string_lossy().into_owned()),
            };
            print_sizes(read, written, &shown);
            self.listed = (
                self.listed.0 + 1,
                self.listed.1 + read,
                self.listed.2 + written,
            );
        }
        Some((written, read))
    }

    fn fail(&mut self, name: &str, fail: Fail) {
        match fail {
            // Like a program that a closed pipe ends, which is what `... | head` does.
            Fail::Write(error) if error.kind() == io::ErrorKind::BrokenPipe => exit(141),
            Fail::Read(error) => self.error(name, error),
            Fail::Write(error) => self.error(name, format!("write error: {error}")),
            Fail::Data(message) => self.error(name, message),
        }
    }

    fn report(&self, name: &str, (original, compressed): (u64, u64), what: &str) {
        if !self.options.verbose || self.options.mode == Mode::List {
            return;
        }
        if self.options.mode == Mode::Test {
            eprintln!("{name}:\t OK");
        } else {
            eprintln!("{name}:\t{:5.1}%{what}", saved(compressed, original));
        }
    }
}

fn print_sizes(compressed: u64, original: u64, name: &str) {
    let saved = saved(compressed, original);
    println!("{compressed:>19} {original:>19} {saved:>5.1}% {name}");
}

/// How much smaller the compressed data is, in percent.
fn saved(compressed: u64, original: u64) -> f64 {
    if original == 0 {
        return 0.0;
    }
    100.0 - 100.0 * compressed as f64 / original as f64
}

/// The header's time field: 0 stands for none.
fn seconds(time: SystemTime) -> u32 {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_secs().try_into().unwrap_or(0)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// The name of the original file, if `name` ends like that of a compressed one.
fn without_suffix(name: &OsStr, own: &str) -> Option<OsString> {
    let known = [
        (own, ""),
        (".gz", ""),
        (".tgz", ".tar"),
        (".taz", ".tar"),
        ("-gz", ""),
        (".z", ""),
        ("-z", ""),
        ("_z", ""),
    ];
    known.iter().find_map(|(suffix, replacement)| {
        let mut stem = system::strip_suffix(name, suffix)?;
        stem.push(replacement);
        Some(stem)
    })
}

fn confirm(name: &str) -> bool {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return false;
    }
    eprint!("{PROGRAM}: {name} already exists. Overwrite it (y or n)? ");
    let _ = io::stderr().flush();
    let mut answer = String::new();
    let _ = io::stdin().read_line(&mut answer);
    answer.trim_start().starts_with(['y', 'Y'])
}

/// Keep the temporary file beside its destination so the rename stays on one filesystem.
fn create(target: &Path) -> io::Result<NamedTempFile> {
    let mut unfinished = UNFINISHED.lock().unwrap_or_else(|lock| lock.into_inner());
    let file = NamedTempFile::new_in(target.parent().unwrap_or(Path::new(".")))?;
    *unfinished = Some(file.path().to_owned());
    Ok(file)
}

fn standard_files() -> io::Result<(File, File)> {
    Ok((standard(io::stdin())?, standard(io::stdout())?))
}

use system::standard;

#[cfg(unix)]
mod system {
    use super::*;
    use std::os::fd::AsFd;
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::os::unix::fs::{fchown, MetadataExt, PermissionsExt};

    /// Standard input or output without the buffer that the standard library puts around it.
    pub fn standard(stream: impl AsFd) -> io::Result<File> {
        Ok(stream.as_fd().try_clone_to_owned()?.into())
    }

    pub fn links(metadata: &Metadata) -> u64 {
        metadata.nlink()
    }

    pub fn same_file(input: &Metadata, output: &Metadata) -> bool {
        input.dev() == output.dev() && input.ino() == output.ino()
    }

    pub fn copy_owner_and_mode(from: &Metadata, to: &File) -> io::Result<()> {
        let mut mode = from.mode() & 0o777;
        let now = to.metadata()?;
        if now.uid() != from.uid() {
            // Only root can do this.
            let _ = fchown(to, Some(from.uid()), None);
        }
        if now.gid() != from.gid() && fchown(to, None, Some(from.gid())).is_err() {
            // Another group gets no more than everyone does.
            mode = mode & 0o707 | (mode & 0o007) << 3 & mode;
        }
        to.set_permissions(fs::Permissions::from_mode(mode))
    }

    pub fn bytes(name: &OsStr) -> Vec<u8> {
        name.as_bytes().to_vec()
    }

    /// The last part of a path from a file's header, which can hold anything.
    pub fn file_name(name: &[u8]) -> Option<OsString> {
        let path = Path::new(OsStr::from_bytes(name));
        path.file_name().map(OsStr::to_owned)
    }

    /// `name` without `suffix` in any case, if something is left.
    pub fn strip_suffix(name: &OsStr, suffix: &str) -> Option<OsString> {
        let name = name.as_bytes();
        let at = name.len().checked_sub(suffix.len()).filter(|&at| at > 0)?;
        let (stem, end) = name.split_at(at);
        (end.eq_ignore_ascii_case(suffix.as_bytes()) && !stem.ends_with(b"/"))
            .then(|| OsString::from_vec(stem.to_vec()))
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::os::windows::io::AsHandle;

    pub fn standard(stream: impl AsHandle) -> io::Result<File> {
        Ok(stream.as_handle().try_clone_to_owned()?.into())
    }

    pub fn links(_: &Metadata) -> u64 {
        1
    }

    pub fn copy_owner_and_mode(_: &Metadata, _: &File) -> io::Result<()> {
        Ok(())
    }

    pub fn bytes(name: &OsStr) -> Vec<u8> {
        name.to_string_lossy().into_owned().into_bytes()
    }

    pub fn file_name(name: &[u8]) -> Option<OsString> {
        let name = String::from_utf8_lossy(name);
        // A colon would name a drive or a stream of another file.
        let last = Path::new(&*name).file_name()?;
        (!last.to_string_lossy().contains(':')).then(|| last.to_owned())
    }

    pub fn strip_suffix(name: &OsStr, suffix: &str) -> Option<OsString> {
        let name = name.to_str()?;
        let at = name.len().checked_sub(suffix.len()).filter(|&at| at > 0)?;
        let (stem, end) = (name.get(..at)?, name.get(at..)?);
        (end.eq_ignore_ascii_case(suffix) && !stem.ends_with(['/', '\\'])).then(|| stem.into())
    }
}
