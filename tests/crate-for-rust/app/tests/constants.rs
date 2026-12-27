//! Constants from Nozomi: `pub const` where Rust can have one, and a function elsewhere.

use constants::{Kind, Size, Team};

const DOUBLE: u32 = constants::LIMIT * 2;
const ROOM: [u8; constants::SIZES.len()] = [0; 3];

#[test]
fn rust_has_them_as_constants() {
    assert_eq!((constants::LIMIT, constants::HALF_LIMIT, DOUBLE, ROOM.len()), (2000, 1000, 4000, 3));
    assert_eq!((constants::LOWEST, constants::LETTER, constants::IS_OPEN), (i64::MIN, '\'', true));
    assert_eq!((constants::TAX, constants::SMALL_TAX), (0.25, -0.1));
    assert_eq!(constants::SHOP, "Tea & \"Co\"");
    assert_eq!((constants::SIZES, constants::NAMES), (&[1, 2, 2000][..], &["ada", "Tea & \"Co\""][..]));
    assert_eq!(constants::ROWS, [&[1][..], &[], &[2, 3]]);
    assert_eq!((constants::PAIR, constants::MAYBE, constants::NOBODY), (("tea", 5), Some("tea"), None));
    assert_eq!(constants::START, Size { width: 3, height: 2000 });
    assert!(matches!(constants::KIND, Kind::Other { size: Size { width: 3, .. }, most: Some(4) }));
    assert!(constants::is_too_many(DOUBLE));
}

#[test]
fn others_are_functions() {
    assert_eq!(constants::team(), Team { names: vec!["ada".into()], size: 1 });
    assert_eq!((constants::ages().len(), constants::long_name()), (0, "Tea & \"Co\" 2000".into()));
    // Its value doesn't fit, which stops a program in Nozomi where it is used.
    assert!(std::panic::catch_unwind(constants::too_much).is_err());
}
