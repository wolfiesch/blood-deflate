//! Runs the program on real files. flate2 is the independent judge of what it writes.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, UNIX_EPOCH};
use tempfile::{tempdir, TempDir};

const PROGRAM: &str = env!("CARGO_BIN_EXE_wolf-zip");

fn run(folder: &TempDir, arguments: &[&str]) -> Output {
    Command::new(PROGRAM)
        .args(arguments)
        .current_dir(folder)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

/// Runs with `input` at standard input, and expects the given exit code.
fn pipe(arguments: &[&str], input: &[u8], code: i32) -> Vec<u8> {
    let mut child = Command::new(PROGRAM)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_vec();
    // The program may stop reading early.
    let feed = std::thread::spawn(move || drop(stdin.write_all(&input)));
    let output = child.wait_with_output().unwrap();
    feed.join().unwrap();
    let message = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "{arguments:?}: {message}");
    output.stdout
}

fn messages(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Text-like data that does not repeat itself from block to block.
fn sample(length: usize) -> Vec<u8> {
    let mut state = 7u32;
    let mut data = Vec::with_capacity(length + 16);
    while data.len() < length {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let word = (state >> 20) % 600;
        write!(data, "{:x} ", word * word).unwrap();
    }
    data.truncate(length);
    data
}

fn unpack(file: &[u8]) -> Vec<u8> {
    let mut back = Vec::new();
    let mut decoder = flate2::bufread::MultiGzDecoder::new(file);
    decoder.read_to_end(&mut back).unwrap();
    back
}

fn exists(folder: &TempDir, name: &str) -> bool {
    folder.path().join(name).exists()
}

fn write(folder: &TempDir, name: &str, data: &[u8]) {
    fs::write(folder.path().join(name), data).unwrap();
}

fn read(folder: &TempDir, name: &str) -> Vec<u8> {
    fs::read(folder.path().join(name)).unwrap()
}

#[test]
fn output_is_valid_and_the_same_on_any_number_of_threads() {
    let block = 32 << 10;
    // Around the ends of blocks, and more blocks than fit in the queue.
    for length in [0, 1, block - 1, block, block + 1, 2 * block, 40 * block + 5] {
        let data = sample(length);
        for level in ["0", "1", "6", "9"] {
            let arguments = |threads| ["--blocksize=32", "--level", level, "-p", threads];
            let one = pipe(&arguments("1"), &data, 0);
            assert!(unpack(&one) == data, "{length} at {level}");
            for threads in ["2", "7"] {
                assert!(pipe(&arguments(threads), &data, 0) == one);
            }
            assert!(pipe(&["-d", "-p1"], &one, 0) == data);
            assert!(pipe(&["-d", "-p2"], &one, 0) == data);
        }
    }
}

#[test]
fn replaces_files_and_keeps_their_mode_and_time() {
    let folder = tempdir().unwrap();
    let data = sample(3_000_000);
    write(&folder, "a.txt", &data);
    let path = folder.path().join("a.txt");
    let time = UNIX_EPOCH + Duration::from_secs(1_000_000_007);
    let file = File::options().write(true).open(&path).unwrap();
    file.set_times(fs::FileTimes::new().set_modified(time))
        .unwrap();
    #[cfg(unix)]
    set_mode(&path, 0o640);

    for (arguments, from, to) in [
        (&["a.txt"][..], "a.txt", "a.txt.gz"),
        (&["-d", "a.txt.gz"], "a.txt.gz", "a.txt"),
        (&["a.txt"], "a.txt", "a.txt.gz"),
        // The name can be given without its suffix.
        (&["-d", "a.txt"], "a.txt.gz", "a.txt"),
    ] {
        let output = run(&folder, arguments);
        assert!(output.status.success(), "{}", messages(&output));
        assert!(!exists(&folder, from) && exists(&folder, to));
        let metadata = fs::metadata(folder.path().join(to)).unwrap();
        assert_eq!(metadata.modified().unwrap(), time);
        #[cfg(unix)]
        assert_eq!(mode(&metadata), 0o640);
    }
    assert!(read(&folder, "a.txt") == data);
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
fn mode(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o7777
}

#[test]
fn damaged_files_are_kept_and_leave_no_output() {
    let folder = tempdir().unwrap();
    let data = sample(2_000_000);
    let good = pipe(&[], &data, 0);
    let mut flipped = good.clone();
    let at = flipped.len() - 6;
    flipped[at] ^= 1;
    for (file, message) in [
        (&good[..good.len() - 1], "unexpected end of file"),
        (&good[..good.len() / 2], "unexpected end of file"),
        (&good[..5], "unexpected end of file"),
        (&flipped, "checksum error"),
        (b"plain text", "not in gzip format"),
        (b"", "unexpected end of file"),
    ] {
        write(&folder, "a.gz", file);
        for threads in ["-p1", "-p2"] {
            let output = run(&folder, &["-d", threads, "a.gz"]);
            assert_eq!(output.status.code(), Some(1));
            assert!(messages(&output).contains(message), "{}", messages(&output));
            assert!(!exists(&folder, "a") && read(&folder, "a.gz") == file);
        }
        assert_eq!(run(&folder, &["-t", "a.gz"]).status.code(), Some(1));

        write(&folder, "a", b"previous output");
        let output = run(&folder, &["-df", "a.gz"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(messages(&output).contains(message), "{}", messages(&output));
        assert_eq!(read(&folder, "a"), b"previous output");
        assert_eq!(read(&folder, "a.gz"), file);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
        fs::remove_file(folder.path().join("a")).unwrap();
    }
    // What could be read is still of use at standard output.
    let start = pipe(&["-dc"], &good[..good.len() / 2], 1);
    assert!(start.len() > data.len() / 3 && data.starts_with(&start));
}

#[test]
fn reads_several_members_then_padding_or_garbage() {
    let (a, b) = (sample(700_000), sample(10));
    let both = [&a[..], &b, &b].concat();
    let members = [pipe(&[], &a, 0), pipe(&[], &b, 0), pipe(&["-1"], &b, 0)].concat();
    let with = |end: &[u8]| [&members[..], end].concat();
    assert!(pipe(&["-d"], &members, 0) == both);
    assert!(pipe(&["-d"], &with(&[0; 600_000]), 0) == both);
    assert!(pipe(&["-d"], &with(b"garbage"), 2) == both);
    assert!(pipe(&["-d"], &with(b"\0\0garbage"), 2) == both);
    assert!(pipe(&["-d"], &with(b"\x1f"), 2) == both);
    // This one starts another member.
    assert!(pipe(&["-d"], &with(b"\x1f\x8b"), 1) == both);
}

#[test]
fn a_stored_name_cannot_leave_the_folder() {
    let folder = tempdir().unwrap();
    fs::create_dir(folder.path().join("in")).unwrap();
    for (stored, restored) in [
        (&b"other.txt"[..], "in/other.txt"),
        (b"../../up.txt", "in/up.txt"),
        (b"/tmp/abs.txt", "in/abs.txt"),
        (b"..", "in/a"),
        (b"", "in/a"),
    ] {
        let mut file = vec![0x1f, 0x8b, 8, 8, 7, 0, 0, 0, 0, 3];
        file.extend_from_slice(stored);
        file.push(0);
        file.extend_from_slice(&pipe(&["-n"], b"data", 0)[10..]);
        write(&folder, "in/a.gz", &file);
        let output = run(&folder, &["-dN", "in/a.gz"]);
        assert!(output.status.success(), "{}", messages(&output));
        let path = folder.path().join(restored);
        let time = fs::metadata(&path).unwrap().modified().unwrap();
        assert_eq!(time, UNIX_EPOCH + Duration::from_secs(7));
        fs::remove_file(path).unwrap();
        assert_eq!(fs::read_dir(folder.path().join("in")).unwrap().count(), 0);
    }
}

#[test]
fn refuses_to_overwrite_the_input_even_when_forced() {
    let folder = tempdir().unwrap();
    write(&folder, "a.gz", b"original");
    assert!(run(&folder, &["-fN", "a.gz"]).status.success());
    let compressed = read(&folder, "a.gz.gz");
    fs::rename(folder.path().join("a.gz.gz"), folder.path().join("a.gz")).unwrap();
    for flags in ["-dfN", "-dfNk"] {
        let result = run(&folder, &[flags, "a.gz"]);
        assert_eq!(result.status.code(), Some(1));
        assert!(messages(&result).contains("same file"));
        assert_eq!(read(&folder, "a.gz"), compressed);
    }
    fs::hard_link(folder.path().join("a.gz"), folder.path().join("a")).unwrap();
    let result = run(&folder, &["-df", "a.gz"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(messages(&result).contains("same file"));
    assert_eq!(read(&folder, "a.gz"), compressed);
    assert_eq!(read(&folder, "a"), compressed);
}

#[test]
fn overwrites_only_when_told_to() {
    let folder = tempdir().unwrap();
    write(&folder, "a", b"new");
    write(&folder, "a.gz", b"old");
    let output = run(&folder, &["a"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(read(&folder, "a.gz") == b"old" && read(&folder, "a") == b"new");

    assert!(run(&folder, &["-fk", "a"]).status.success());
    assert!(unpack(&read(&folder, "a.gz")) == b"new" && read(&folder, "a") == b"new");

    // Compressed files are only compressed again when told to.
    assert!(run(&folder, &["a.gz"]).status.success());
    assert!(exists(&folder, "a.gz") && !exists(&folder, "a.gz.gz"));
    assert!(run(&folder, &["-f", "a.gz"]).status.success());
    assert!(unpack(&unpack(&read(&folder, "a.gz.gz"))) == b"new");
}

#[test]
fn goes_through_folders() {
    let folder = tempdir().unwrap();
    fs::create_dir_all(folder.path().join("d/e")).unwrap();
    write(&folder, "d/one", b"1");
    write(&folder, "d/e/two", b"2");
    write(&folder, "d/three.gz", &pipe(&[], b"3", 0));
    assert_eq!(run(&folder, &["d"]).status.code(), Some(2));
    assert!(exists(&folder, "d/one"));

    assert_eq!(run(&folder, &["-r", "d"]).status.code(), Some(0));
    assert!(exists(&folder, "d/one.gz") && exists(&folder, "d/e/two.gz"));
    assert!(!exists(&folder, "d/three.gz.gz"));

    assert_eq!(run(&folder, &["-dr", "d"]).status.code(), Some(0));
    assert!(read(&folder, "d/one") == b"1" && read(&folder, "d/e/two") == b"2");
    assert!(read(&folder, "d/three") == b"3");
}

#[cfg(unix)]
#[test]
fn leaves_links_alone_and_answers_to_the_usual_names() {
    use std::os::unix::fs::symlink;
    let folder = tempdir().unwrap();
    write(&folder, "a", b"data");
    symlink("a", folder.path().join("soft")).unwrap();
    assert_eq!(run(&folder, &["soft"]).status.code(), Some(1));
    fs::hard_link(folder.path().join("a"), folder.path().join("hard")).unwrap();
    assert_eq!(run(&folder, &["hard"]).status.code(), Some(2));
    assert!(exists(&folder, "soft") && exists(&folder, "hard"));
    fs::remove_file(folder.path().join("hard")).unwrap();
    assert!(run(&folder, &["a"]).status.success());

    let called = |name: &str, arguments: &[&str]| {
        let link = folder.path().join(name);
        symlink(PROGRAM, &link).unwrap();
        let output = Command::new(link)
            .args(arguments)
            .current_dir(&folder)
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", messages(&output));
        output.stdout
    };
    assert_eq!(called("zcat", &["a.gz"]), b"data");
    assert!(exists(&folder, "a.gz"));
    // With -f, zcat passes on what is not compressed.
    write(&folder, "plain", b"as is");
    assert_eq!(called("gzcat", &["-f", "a.gz", "plain"]), b"dataas is");
    called("gunzip", &["a.gz"]);
    assert!(read(&folder, "a") == b"data" && !exists(&folder, "a.gz"));
}
