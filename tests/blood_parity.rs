//! Every setting of the Blood encoder is a level of [`Deflater::matching_blood`] under another
//! number. Its output must equal Blood's, byte for byte, and must decode.

mod corpus;

use std::io::Read;

use blood_deflate::Deflater;

/// CRC-32 of the streams Blood v0.0.22 writes at levels 0 to 9 for every input of one kind, in
/// corpus order. They come from Blood itself. A change here means the output has diverged.
const BLOOD: [(&str, [u32; 10]); 9] = [
    (
        "random",
        [
            0x9846_7802,
            0xba82_cb16,
            0xb223_d93a,
            0xa7dc_b52b,
            0xa901_9fa7,
            0xa901_9fa7,
            0x7d31_a47b,
            0x7d31_a47b,
            0x7d31_a47b,
            0x7d31_a47b,
        ],
    ),
    (
        "skewed",
        [
            0x7eaf_74f1,
            0xc8d1_3460,
            0xf7a2_0adb,
            0x0dd7_efbc,
            0xe7b3_430b,
            0x425b_c1fe,
            0xa30d_4671,
            0x2883_897a,
            0xaec3_c977,
            0xaa19_ebc1,
        ],
    ),
    (
        "zeros",
        [
            0xc256_f6a4,
            0x66e0_0faf,
            0x66e0_0faf,
            0x66e0_0faf,
            0x66e0_0faf,
            0x66e0_0faf,
            0x344f_e119,
            0x344f_e119,
            0x344f_e119,
            0x344f_e119,
        ],
    ),
    (
        "text",
        [
            0xe607_5781,
            0x8d75_1b04,
            0x71ff_f135,
            0xa0c1_e3bc,
            0x5506_527f,
            0x65f0_eade,
            0x5301_5251,
            0x6483_05b8,
            0xc8af_aea5,
            0x587e_44bb,
        ],
    ),
    (
        "sheet",
        [
            0x1837_3bc1,
            0x39d0_3539,
            0xebeb_b1ab,
            0xd23f_8254,
            0xfe6f_89ac,
            0xf4b0_b38b,
            0x5aa9_e341,
            0x8dc7_a6b7,
            0xe461_0a67,
            0x5160_1935,
        ],
    ),
    (
        "periodic",
        [
            0xc88e_e82d,
            0xc693_35e7,
            0x6123_02c5,
            0x7fed_ad73,
            0x5779_f28d,
            0x4a29_a8c2,
            0x6afa_aaf9,
            0x1606_b0ba,
            0x2895_7c36,
            0x8928_45f3,
        ],
    ),
    (
        "far",
        [
            0xcdce_7d93,
            0xae47_ad9a,
            0x38a6_0e13,
            0x7ac1_5d5c,
            0x2947_020d,
            0x7c8c_85b1,
            0x51e4_1b58,
            0x30c0_721d,
            0x1dcd_35f8,
            0x86eb_60f6,
        ],
    ),
    (
        "sparse",
        [
            0xbaa0_1a83,
            0xf8ae_d90f,
            0xf38e_0779,
            0xedf2_a1c7,
            0x886a_f7f3,
            0x18e2_7911,
            0x625c_b3fd,
            0x5bd5_0275,
            0xd831_171e,
            0x7d7b_6f08,
        ],
    ),
    (
        "mixed",
        [
            0x83c0_27ee,
            0x53cc_0c66,
            0xabdf_e547,
            0x45c2_ba8e,
            0xb8c5_8f35,
            0xb2d2_6e0d,
            0x108a_8e23,
            0x5f38_1129,
            0x79c4_ba65,
            0x8d28_5916,
        ],
    ),
];

/// Our level for each of Blood's. Level 5 is ours alone.
const OURS: [u8; 10] = [0, 2, 1, 3, 4, 6, 7, 8, 9, 10];

fn check(blood: u8) {
    let level = OURS[usize::from(blood)];
    let cases = corpus::all();
    // One encoder for the whole corpus: stale tables from another input must never show.
    let mut encoder = Deflater::matching_blood();
    let mut stream = Vec::new();
    let mut decoded = Vec::new();
    for (kind, want) in BLOOD {
        let mut crc = flate2::Crc::new();
        for (name, data) in cases.iter().filter(|(name, _)| name.starts_with(kind)) {
            stream.clear();
            encoder.deflate(data, level, &mut stream);
            crc.update(&stream);
            decoded.clear();
            flate2::read::DeflateDecoder::new(&stream[..])
                .read_to_end(&mut decoded)
                .unwrap_or_else(|e| panic!("level {level}, {name}: {e}"));
            assert!(
                decoded == *data,
                "level {level}, {name}: decodes to other bytes"
            );
        }
        assert_eq!(
            crc.sum(),
            want[usize::from(blood)],
            "level {level}, {kind}: not the bytes of Blood's level {blood}"
        );
    }
}

macro_rules! levels {
    ($($name:ident $blood:literal)*) => {
        $(#[test]
        fn $name() {
            check($blood);
        })*
    };
}
levels! {
    blood_0 0 blood_1 1 blood_2 2 blood_3 3 blood_4 4
    blood_5 5 blood_6 6 blood_7 7 blood_8 8 blood_9 9
}

#[test]
fn the_default_encoder_decodes_at_every_level() {
    let cases = corpus::all();
    let mut encoder = Deflater::new();
    let mut stream = Vec::new();
    let mut decoded = Vec::new();
    for level in 0..=10 {
        for (name, data) in &cases {
            stream.clear();
            encoder.deflate(data, level, &mut stream);
            decoded.clear();
            flate2::read::DeflateDecoder::new(&stream[..])
                .read_to_end(&mut decoded)
                .unwrap_or_else(|e| panic!("level {level}, {name}: {e}"));
            assert!(
                decoded == *data,
                "level {level}, {name}: decodes to other bytes"
            );
        }
    }
}

#[test]
fn zlib_wraps_the_same_stream() {
    let (_, data) = corpus::all()
        .into_iter()
        .find(|(name, _)| name == "sheet-50000")
        .unwrap();
    for level in [0, 1, 3, 5, 6, 10, 200] {
        let stream = blood_deflate::zlib(&data, level);
        assert_eq!(
            stream[2..stream.len() - 4],
            blood_deflate::deflate(&data, level.min(10))
        );
        let mut decoded = Vec::new();
        flate2::read::ZlibDecoder::new(&stream[..])
            .read_to_end(&mut decoded)
            .unwrap();
        assert!(decoded == data);
    }
}
