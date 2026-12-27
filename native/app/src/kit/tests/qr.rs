//! The QR code against another encoder.

use crate::kit::qr::encode;

// Expected codes made by another encoder (OpenCV's QRCodeEncoder, level M, byte mode), which its own decoder reads
// back: one hexadecimal row per line of modules, dark = 1.
fn from_hex(rows: &[&str]) -> Vec<Vec<bool>> {
    let bits = |row: &str| u64::from_str_radix(row, 16).expect("a row");
    rows.iter().map(|row| (0..rows.len()).rev().map(|at| bits(row) >> at & 1 == 1).collect()).collect()
}

const VERSION_7: [&str; 45] = [
    "1fd66596617f",
    "104975697241",
    "17595a699a5d",
    "1746aa966b5d",
    "174475f66f5d",
    "105ee5199841",
    "1fd55555557f",
    "0007351d6500",
    "146c55f99d25",
    "1035c96a9237",
    "12fb199a6a39",
    "132b36966568",
    "19fb76699996",
    "16bbe9699a96",
    "1e71e9966669",
    "03a3d6969569",
    "15cf16695896",
    "1c1b09699a96",
    "016179960469",
    "051346966769",
    "17fd37f999f6",
    "1d190b19991a",
    "055adb56655d",
    "111fa7156d19",
    "17fefdf19bf2",
    "0c08c1909a65",
    "04ffd7986069",
    "10a0aa666599",
    "16d6c4699b86",
    "080fe5999a66",
    "18eeff9664f9",
    "18a9c6669549",
    "145ab069fb96",
    "0c8f79993a66",
    "016edf96b569",
    "0f2916666699",
    "135b31f99bf6",
    "001cbb199b1a",
    "1fdf2756655d",
    "10491b116b19",
    "1741bbf19df2",
    "1742b99b9a67",
    "175026646199",
    "104412666598",
    "1fd989999a65",
];

const VERSION_10: [&str; 57] = [
    "1fc963f8ca1de7f",
    "1047ae24ad60a41",
    "175e747148b9e5d",
    "17598f1c4b0425d",
    "175bd9e7e38f25d",
    "10500e84756b441",
    "1fd55555555557f",
    "001e5b1c5a35a00",
    "17c54287ed4247c",
    "0d381630e1ca38c",
    "16d2d34c9d354eb",
    "1713e1e47a8e51d",
    "1bfe54562bca280",
    "0ca184aceb8e38d",
    "15c717c605539ca",
    "03097e2eb29993d",
    "0275af4167ce8c1",
    "0483e97be3be129",
    "177f6a328d51edc",
    "03aee911b6df11f",
    "145dcb44238e284",
    "132bedb6938e3a1",
    "0fee78f97b00e66",
    "179ce74b5835a3e",
    "1cf0b6748b8a4c8",
    "19b9a4ff71a6b25",
    "0bfff977ce51ffa",
    "0f1b5b6c5235112",
    "0754f78561f9951",
    "1d11aa3c615331a",
    "07fd97b7ed607f6",
    "080f104e18f9a6f",
    "1e7881f36b24020",
    "158eedd4419f10c",
    "004fc87fcd6048f",
    "0232bc9101b9adc",
    "05fbf482e3ae038",
    "0c3941b5e39e147",
    "0967be93f6e249e",
    "1291c86d1831e4e",
    "0f7b150c438e07a",
    "12250244a29c04d",
    "1bfe116c47c0d16",
    "0518ca19387974c",
    "0f4e0c87638e09b",
    "1331d350c29c2c1",
    "14efa9ec774e3ad",
    "1f3b2097de6024f",
    "00718e47e19f1f0",
    "0016d93c51bd315",
    "1fc241954e60d5c",
    "1052956c7a17b1f",
    "1752cd9fe38e9f1",
    "175e3aa181ac0d4",
    "175f7d880d53788",
    "1048666cd8359a4",
    "1fd8984a05ced22",
];

/// is the standard code at version 7: four blocks interleaved, alignment patterns, version bits
#[test]
fn is_the_standard_code_at_version_7() {
    assert_eq!(encode(&format!("https://x.ts.net/link#{}", "Z".repeat(100))), Some(from_hex(&VERSION_7)));
}

/// is the standard code at version 10: a 16-bit length, blocks of two sizes, UTF-8 text
#[test]
fn is_the_standard_code_at_version_10() {
    assert_eq!(encode(&format!("https://studio-mac.tail0000aa.ts.net/link#{}", "Réglages-Appareils-".repeat(8))), Some(from_hex(&VERSION_10)));
}

/// takes the smallest version that holds the text, and none past version 10
#[test]
fn takes_the_smallest_version_that_holds_the_text_and_none_past_10() {
    // byte capacities at level M: 14 bytes in version 1, 213 in version 10
    let size = |bytes| encode(&"a".repeat(bytes)).map(|code| code.len());
    assert_eq!([14, 15, 213, 214].map(size), [Some(21), Some(25), Some(57), None]);
}
