//! pack OUT_DIR CORPUS_DIR... : writes `cases.pk`, and what this crate makes of it at the level
//! matching each of Blood's, for `parity/run.sh` to compare with Blood.
use blood_deflate_fuzz::expand;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut cases = Vec::new();
    for dir in &args[2..] {
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        for file in files {
            let bytes = std::fs::read(file).unwrap();
            if dir.contains("shapes") {
                cases.push(expand(bytes.get(2..).unwrap_or(&[]), 1 << 19));
            } else {
                cases.push(bytes);
            }
        }
    }
    // Random programs, up to 4 MiB each.
    let mut x = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..400 {
        let program: Vec<u8> = (0..400)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                (x >> 32) as u8
            })
            .collect();
        cases.push(expand(&program, 1 << (12 + x % 11)));
    }
    let mut pack = (cases.len() as u64).to_le_bytes().to_vec();
    cases.iter().for_each(|c| pack.extend((c.len() as u64).to_le_bytes()));
    cases.iter().for_each(|c| pack.extend(c));
    std::fs::write(format!("{}/cases.pk", args[1]), &pack).unwrap();
    println!("{} cases, {} bytes", cases.len(), cases.iter().map(Vec::len).sum::<usize>());
    std::thread::scope(|s| {
        for (blood, level) in [0, 2, 1, 3, 4, 6, 7, 8, 9, 10].into_iter().enumerate() {
            let (cases, dir) = (&cases, &args[1]);
            s.spawn(move || {
                let mut encoder = blood_deflate::Deflater::matching_blood();
                let (mut out, mut sizes) = (Vec::new(), String::new());
                for case in cases {
                    let before = out.len();
                    encoder.deflate(case, level, &mut out);
                    sizes += &format!("{}\n", out.len() - before);
                }
                std::fs::write(format!("{dir}/rust.{blood}"), out).unwrap();
                std::fs::write(format!("{dir}/rust.{blood}.sizes"), sizes).unwrap();
            });
        }
    });
}
