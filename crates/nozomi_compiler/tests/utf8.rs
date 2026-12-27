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

/// The bytes at the ends of all ranges that the standard has, four in a row.
#[test]
fn it_knows_every_range() {
    let ends = [
        0, 0x41, 0x7f, 0x80, 0x8f, 0x90, 0x9f, 0xa0, 0xbf, 0xc0, 0xc1, 0xc2, 0xdf, 0xe0, 0xe1, 0xec, 0xed, 0xee, 0xef,
        0xf0, 0xf1, 0xf3, 0xf4, 0xf5, 0xf7, 0xf8, 0xff,
    ];

    for a in ends {
        for b in ends {
            for c in ends {
                for d in ends {
                    agrees(&[a, b, c, d]);
                    agrees(&[a, b, c, d, b'a']);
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
