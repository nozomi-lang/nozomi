//! `is_utf8` must agree with Rust, wherever a character stands.

use nozomi_compiler::is_utf8;

fn agrees(bytes: &[u8]) {
    assert_eq!(is_utf8(bytes), std::str::from_utf8(bytes).is_ok(), "{bytes:?}");
}

/// Each piece at each place around the ends of the blocks, after ASCII and after other
/// characters, with something behind it and without.
#[test]
fn it_says_what_rust_says() {
    let good = ["é", "€", "🎉", "\u{7ff}", "\u{800}", "\u{d7ff}", "\u{e000}", "\u{10ffff}", "éé€🎉🎉"];
    let bad: [&[u8]; 10] = [
        b"\x80",
        b"\xc3",
        b"\xe2\x82",
        b"\xf0\x9f\x8e",
        b"\xc0\x80",
        b"\xe0\x80\x80",
        b"\xed\xa0\x80",
        b"\xf4\x90\x80\x80",
        b"\xff",
        b"\x80\x80\x80\x80\x80\x80",
    ];

    for piece in good.iter().map(|text| text.as_bytes()).chain(bad) {
        for before in 0..200 {
            for start in ["a", "é"] {
                for end in ["", "a", "é"] {
                    let mut bytes = start.repeat(before / start.len()).into_bytes();
                    bytes.resize(before, b'a');
                    bytes.extend_from_slice(piece);
                    bytes.extend_from_slice(end.repeat(70).as_bytes());
                    agrees(&bytes);
                }
            }
        }
    }
}

#[test]
fn it_agrees_on_changed_texts() {
    let text = "Žofia läuft 🎉 €uro — 日本語 and a lot of plain text that goes on for a while. ".repeat(5);
    let mut seed: u64 = 1;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };

    for _ in 0..50_000 {
        let start = random() % text.len();
        let mut bytes = text.as_bytes()[start..start + random() % (text.len() - start)].to_vec();

        if let Some(at) = random().checked_rem(bytes.len()) {
            bytes[at] = random() as u8;
        }

        agrees(&bytes);
    }
}
