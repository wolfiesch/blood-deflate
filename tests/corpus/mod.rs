//! Deterministic inputs that reach every size class, hash width and block decision.

/// SplitMix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

type Fill = fn(&mut Rng, usize) -> Vec<u8>;

const KINDS: [(&str, Fill); 9] = [
    ("random", random),
    ("skewed", skewed),
    ("zeros", |_, n| vec![0; n]),
    ("text", text),
    ("sheet", sheet),
    ("periodic", periodic),
    ("far", far),
    ("sparse", sparse),
    ("mixed", mixed),
];

const SMALL: [usize; 34] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 16, 17, 18, 31, 32, 33, 34, 35, 64, 65, 100, 255,
    256, 257, 258, 259, 512, 777, 1_022, 1_023, 1_024,
];
const MEDIUM: [usize; 27] = [
    1_025, 1_500, 2_047, 2_048, 2_049, 4_095, 4_096, 4_097, 4_104, 4_105, 8_191, 8_192, 8_193,
    16_384, 16_385, 32_767, 32_768, 32_769, 32_801, 50_000, 65_535, 65_536, 65_537, 102_440,
    262_143, 262_144, 262_145,
];

/// Every input, named `kind-size`.
pub fn all() -> Vec<(String, Vec<u8>)> {
    let mut cases = Vec::new();
    for (k, (kind, fill)) in KINDS.into_iter().enumerate() {
        for n in SMALL.into_iter().chain(MEDIUM).chain([1_200_000]) {
            let mut data = fill(&mut Rng((k * 10_000_000 + n) as u64), n);
            data.truncate(n);
            assert_eq!(data.len(), n);
            cases.push((format!("{kind}-{n}"), data));
        }
    }
    cases
}

fn random(rng: &mut Rng, n: usize) -> Vec<u8> {
    (0..n).map(|_| rng.next() as u8).collect()
}

/// Few distinct bytes at very uneven rates, so matches are short and Huffman codes are deep.
fn skewed(rng: &mut Rng, n: usize) -> Vec<u8> {
    (0..n)
        .map(|_| b'a' + rng.next().trailing_zeros().min(25) as u8)
        .collect()
}

fn text(rng: &mut Rng, n: usize) -> Vec<u8> {
    let words: Vec<Vec<u8>> = (0..900)
        .map(|_| {
            (0..2 + rng.below(9))
                .map(|_| b'a' + (rng.below(26) * rng.below(26) / 26) as u8)
                .collect()
        })
        .collect();
    let mut out = Vec::with_capacity(n + 16);
    while out.len() < n {
        let pick = rng.below(900) * rng.below(900) / 900;
        out.extend_from_slice(&words[pick]);
        out.extend_from_slice(if rng.below(11) == 0 { b".\n" } else { b" " });
    }
    out
}

fn sheet(rng: &mut Rng, n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n + 128);
    let mut row = 1;
    while out.len() < n {
        out.extend_from_slice(format!("<row r=\"{row}\" spans=\"1:6\">").as_bytes());
        for col in b'A'..=b'F' {
            let (col, v) = (col as char, rng.below(1_000_000));
            let cell = match rng.below(4) {
                0 => format!("<c r=\"{col}{row}\" t=\"s\"><v>{}</v></c>", v % 4_000),
                1 => format!("<c r=\"{col}{row}\" s=\"3\"><f>SUM(A{row}:B{row})</f><v>{v}</v></c>"),
                _ => format!(
                    "<c r=\"{col}{row}\" s=\"{}\"><v>{}.{:02}</v></c>",
                    v % 7,
                    v / 100,
                    v % 100
                ),
            };
            out.extend_from_slice(cell.as_bytes());
        }
        out.extend_from_slice(b"</row>");
        row += 1;
    }
    out
}

/// A short period with rare damage.
fn periodic(rng: &mut Rng, n: usize) -> Vec<u8> {
    let period = 1 + rng.below(40);
    let unit = random(rng, period);
    (0..n)
        .map(|i| {
            if rng.below(700) == 0 {
                rng.next() as u8
            } else {
                unit[i % period]
            }
        })
        .collect()
}

/// Incompressible except for long matches around the largest legal distance.
fn far(rng: &mut Rng, n: usize) -> Vec<u8> {
    let mut out = random(rng, n.min(32_700));
    while out.len() < n {
        let dist = (32_640 + rng.below(140)).min(out.len());
        let from = out.len() - dist;
        for i in 0..rng.below(600) {
            out.push(out[from + i]);
        }
        out.extend(random(rng, 3));
    }
    out
}

/// Random bytes with an occasional short repeat, near the level at which searches turn sparse.
fn sparse(rng: &mut Rng, n: usize) -> Vec<u8> {
    let mut out = random(rng, 64);
    while out.len() < n {
        let burst = rng.below(60);
        out.extend(random(rng, burst));
        let from = out.len() - (1 + rng.below(out.len().min(9_000)));
        for i in 0..3 + rng.below(12) {
            out.push(out[from + i]);
        }
    }
    out
}

/// Long sections of every other kind, so block splits, skips and model resets all happen.
fn mixed(rng: &mut Rng, n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n + 90_000);
    while out.len() < n {
        let section = (n / 9).clamp(16, 1_000) + rng.below((n / 5).clamp(16, 90_000));
        let fill = KINDS[rng.below(8)].1;
        out.extend(fill(rng, section));
    }
    out
}
