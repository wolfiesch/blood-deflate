//! The default encoder may write different bytes in a new version, but never a different size
//! unnoticed. `sizes.txt` holds the size of its output for every input of the corpus.
//!
//! A smaller size fails too: left unrecorded, it would let a later change grow back to the old one.
//! To record new sizes, run `UPDATE_SIZES=1 cargo test --release --test sizes` and commit the file.

mod corpus;

use std::fmt::Write;

use ferroflate::{Deflater, Encoder, Flush};

const LEVELS: usize = 11;
const PART: usize = 128 * 1024;
const HEAD: &str = "\
# Compressed bytes at levels 0 to 10, summed over the inputs of one kind. See sizes.rs.
# small: up to 1 KiB each. medium: up to 256 KiB each. large: one input of 1.2 MB.
# stream: the large input, written to `Encoder` in pieces. parts: the same in parts of 128 KiB.
# flushed: its first 100,000 bytes, written to `Encoder` with a flush every 700 bytes.
";

fn stream(data: &[u8], piece: usize, flush: Flush, level: u8) -> usize {
    let mut encoder = Encoder::new(false, level);
    let mut out = vec![0; 64 * 1024];
    let mut len = 0;
    let end: &[u8] = &[];
    let pieces = data.chunks(piece).map(|piece| (piece, flush));
    for (mut piece, flush) in pieces.chain([(end, Flush::Finish)]) {
        loop {
            let p = encoder.compress(piece, &mut out, flush);
            piece = &piece[p.consumed..];
            len += p.written;
            if piece.is_empty() && !encoder.has_pending_output() {
                break;
            }
            assert!(p.consumed + p.written > 0, "the stream stalled");
        }
    }
    len
}

fn parts(encoder: &mut Deflater, data: &[u8], level: u8, out: &mut Vec<u8>) {
    let mut start = 0;
    while start < data.len() {
        let end = data.len().min(start + PART);
        encoder.deflate_part(&data[..end], start, level, end == data.len(), out);
        start = end;
    }
}

/// The size of every row of the table at one level, in order.
fn measure(cases: &[(String, Vec<u8>)], level: u8) -> Vec<(String, usize)> {
    let mut rows: Vec<(String, usize)> = Vec::new();
    let mut add = |kind: &str, group: &str, size: usize| {
        let name = format!("{kind}-{group}");
        match rows.iter_mut().find(|row| row.0 == name) {
            Some(row) => row.1 += size,
            None => rows.push((name, size)),
        }
    };
    let mut encoder = Deflater::new();
    let mut out = Vec::new();
    for (name, data) in cases {
        let (kind, _) = name.split_once('-').unwrap();
        let group = match data.len() {
            0..=1024 => "small",
            1025..=262_145 => "medium",
            _ => "large",
        };
        out.clear();
        encoder.deflate(data, level, &mut out);
        add(kind, group, out.len());
        if group == "large" {
            add(kind, "stream", stream(data, 10_000, Flush::None, level));
            let flushed = stream(&data[..100_000], 700, Flush::Sync, level);
            add(kind, "flushed", flushed);
            out.clear();
            parts(&mut encoder, data, level, &mut out);
            add(kind, "parts", out.len());
        }
    }
    rows
}

#[test]
fn default_output_keeps_its_recorded_size() {
    let cases = corpus::all();
    let levels: Vec<_> = std::thread::scope(|scope| {
        let cases = &cases;
        let threads: Vec<_> = (0..LEVELS)
            .map(|level| scope.spawn(move || measure(cases, level as u8)))
            .collect();
        threads.into_iter().map(|t| t.join().unwrap()).collect()
    });

    let mut table = HEAD.to_string();
    for row in 0..levels[0].len() {
        write!(table, "{:<16}", levels[0][row].0).unwrap();
        for level in &levels {
            write!(table, " {:>8}", level[row].1).unwrap();
        }
        table.push('\n');
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/sizes.txt");
    if std::env::var_os("UPDATE_SIZES").is_some() {
        std::fs::write(path, table).unwrap();
        return;
    }

    // A checkout may have CRLF line endings.
    let recorded = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    if table == recorded {
        return;
    }
    let mut report = String::new();
    let mut net = [0; LEVELS];
    for new in table.lines().filter(|line| !line.starts_with('#')) {
        let name = new.split_whitespace().next().unwrap();
        let mut rows = recorded.lines();
        let Some(old) = rows.find(|line| line.split_whitespace().next() == Some(name)) else {
            writeln!(report, "    new  {name}").unwrap();
            continue;
        };
        let sizes = |line: &str| -> Vec<i64> {
            let numbers = line.split_whitespace().skip(1);
            numbers.map(|n| n.parse().unwrap()).collect()
        };
        for (level, (old, new)) in sizes(old).into_iter().zip(sizes(new)).enumerate() {
            net[level] += new - old;
            if new != old {
                let word = if new > old { "BIGGER" } else { "smaller" };
                let percent = (new - old) as f64 * 100.0 / old as f64;
                let change = format!("{old} -> {new} bytes ({percent:+.3}%)");
                writeln!(report, "{word:>7}  level {level:>2}  {name}: {change}").unwrap();
            }
        }
    }
    for (level, net) in net.into_iter().enumerate().filter(|(_, net)| *net != 0) {
        writeln!(report, "    net  level {level:>2}  {net:+} bytes").unwrap();
    }
    panic!(
        "compressed sizes differ from tests/sizes.txt\n{report}\
         If this is intended, run `UPDATE_SIZES=1 cargo test --release --test sizes` \
         and commit tests/sizes.txt."
    );
}
