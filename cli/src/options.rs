use crate::PROGRAM;
use lexopt::prelude::*;
use std::path::{Path, PathBuf};
use std::process::exit;
use std::thread;

const HELP: &str = "\
Compress files to .gz on every core, or decompress them.

Usage: wolf-zip [OPTION]... [FILE]...

Each FILE is replaced with FILE.gz, or back with -d. Without a FILE, or for -,
standard input goes to standard output.

  -c, --stdout          write to standard output and keep the files
  -d, --decompress      decompress
  -f, --force           overwrite files, follow links, and use terminals
  -k, --keep            keep the input files
  -l, --list            list the sizes of compressed files
  -n, --no-name         do not store or restore the original name and time
  -N, --name            store or restore the original name and time
  -p, --processes N     compress on N threads (default: one per core)
  -q, --quiet           print no warnings
  -r, --recursive       go through folders
  -S, --suffix SUF      use this suffix instead of .gz
  -t, --test            check compressed files
  -v, --verbose         print the name and ratio of each file
  -0 to -9              from no compression to the best (default: 6)
      --fast, --best    the same as -1 and -9
      --level N         the same as -N, but up to 10: smallest and very slow
      --blocksize N     compress in blocks of N KiB (default: 512)
      --synchronous     have the output on disk before removing the input
  -h, --help            print this help
  -V, --version         print the version
";

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Compress,
    Decompress,
    Test,
    List,
}

pub struct Options {
    pub mode: Mode,
    pub stdout: bool,
    pub force: bool,
    pub keep: bool,
    /// Whether to store or restore names and times. By default they are stored, not restored.
    pub names: Option<bool>,
    pub quiet: bool,
    pub verbose: bool,
    pub recursive: bool,
    pub synchronous: bool,
    pub suffix: String,
    pub level: u8,
    pub threads: usize,
    /// In bytes.
    pub block: usize,
    pub files: Vec<PathBuf>,
}

pub fn parse() -> Result<Options, lexopt::Error> {
    let mut options = Options {
        mode: Mode::Compress,
        stdout: false,
        force: false,
        keep: false,
        names: None,
        quiet: false,
        verbose: false,
        recursive: false,
        synchronous: false,
        suffix: ".gz".into(),
        level: 6,
        threads: 0,
        block: 512 << 10,
        files: Vec::new(),
    };
    let mut arguments = lexopt::Parser::from_env();

    // Under the usual names for it, as links, this decompresses.
    let called = Path::new(arguments.bin_name().unwrap_or_default())
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    if called.ends_with("gunzip") {
        options.mode = Mode::Decompress;
    } else if called.ends_with("zcat") {
        options.mode = Mode::Decompress;
        options.stdout = true;
    }

    while let Some(argument) = arguments.next()? {
        match argument {
            Short('c') | Long("stdout" | "to-stdout") => options.stdout = true,
            Short('d') | Long("decompress" | "uncompress") => options.mode = Mode::Decompress,
            Short('f') | Long("force") => options.force = true,
            Short('k') | Long("keep") => options.keep = true,
            Short('l') | Long("list") => options.mode = Mode::List,
            Short('n') | Long("no-name") => options.names = Some(false),
            Short('N') | Long("name") => options.names = Some(true),
            Short('p') | Long("processes") => {
                options.threads = arguments.value()?.parse()?;
                if !(1..=1024).contains(&options.threads) {
                    return Err("the number of threads must be from 1 to 1024".into());
                }
            }
            Short('q') | Long("quiet") => options.quiet = true,
            Short('r') | Long("recursive") => options.recursive = true,
            Short('S') | Long("suffix") => {
                options.suffix = arguments.value()?.string()?;
                if options.suffix.is_empty() || options.suffix.contains(['/', '\\']) {
                    return Err("this suffix cannot be used".into());
                }
            }
            Short('t') | Long("test") => options.mode = Mode::Test,
            Short('v') | Long("verbose") => options.verbose = true,
            Short(digit @ '0'..='9') => options.level = digit as u8 - b'0',
            Long("fast") => options.level = 1,
            Long("best") => options.level = 9,
            Long("level") => {
                options.level = arguments.value()?.parse()?;
                if options.level > 10 {
                    return Err("the level must be from 0 to 10".into());
                }
            }
            Long("blocksize") => {
                let size: usize = arguments.value()?.parse()?;
                if !(32..=1 << 20).contains(&size) {
                    return Err("the block size must be from 32 KiB to 1 GiB".into());
                }
                options.block = size << 10;
            }
            Long("synchronous") => options.synchronous = true,
            Short('h') | Long("help") => {
                print!("{HELP}");
                exit(0);
            }
            Short('V') | Long("version") => {
                println!("{PROGRAM} {}", env!("CARGO_PKG_VERSION"));
                exit(0);
            }
            Value(file) => options.files.push(file.into()),
            _ => return Err(argument.unexpected()),
        }
    }
    if options.files.is_empty() {
        options.files.push("-".into());
    }
    // On several threads the library's next level costs little time, and its files are smaller.
    if options.level == 6 {
        options.level = 7;
    }
    if options.threads == 0 {
        options.threads = thread::available_parallelism().map_or(1, |cores| cores.get());
    }
    Ok(options)
}
