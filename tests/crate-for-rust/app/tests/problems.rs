//! Errors from Nozomi, as a Rust program handles its own.

use problems::{Error, Place, Problem, Report};

/// `?` needs `std::error::Error`.
fn sum(texts: &[&str]) -> Result<u64, Box<dyn std::error::Error + Send + Sync>> {
    let mut sum = 0;

    for text in texts {
        sum += problems::price(text)?;
    }

    Ok(sum)
}

#[test]
fn an_error_has_a_message() {
    assert_eq!(sum(&["1", "41"]).unwrap(), 42);
    assert_eq!(sum(&["1", "x"]).unwrap_err().to_string(), "the price: `x` is not a number");
    let error = problems::price("y").unwrap_err();
    assert_eq!(
        format!("{error:>9}|{error:?}"),
        "the price: `y` is not a number|Error(\"the price: `y` is not a number\")"
    );
}

#[test]
fn an_error_goes_in_too() {
    assert_eq!(problems::attempt(Ok), Ok(3));
    let stops = |n| if n == 1 { Err(Error::new("no more")) } else { Ok(n) };
    assert_eq!(problems::attempt(stops), Err(Error::new("no more")));
    assert_eq!(format!("{:>8}|{:<8}|", Error::new("late"), Error::new("late")), "    late|late    |");
    assert!(problems::same(&Error::new("a"), &Error::new(String::from("a"))));
    assert_eq!(problems::text_of(Error::new("late")), "late");
}

#[test]
fn an_error_is_inside_other_values() {
    let prices = problems::prices(&["1".into(), "x".into()]);
    assert_eq!(prices, [Ok(1), Err(Error::new("the price: `x` is not a number"))]);
    let Report { line, why } = problems::first_report(&["1".into(), "x".into()]).unwrap();
    assert_eq!((line, why.to_string()), (1, "the price: `x` is not a number".into()));
}

fn total(orders: &[&str]) -> Result<u64, Box<dyn std::error::Error>> {
    orders.iter().try_fold(0, |sum, text| Ok(sum + problems::order(text)?.1))
}

/// The text is what Nozomi prints.
#[test]
fn an_own_error_works_like_any_other() {
    assert_eq!(total(&["tea=2", "jam=40"]).unwrap(), 42);
    assert_eq!(total(&["tea=x"]).unwrap_err().to_string(), "\"x\" isn't a price");
    assert_eq!(Problem::Empty.to_string(), "the order is empty");
    let many = Problem::TooMany { name: "tea".into(), count: 100 };
    assert_eq!(problems::order("tea=5000"), Err(many.clone()));
    assert_eq!(format!("{many}, {many:>30}"), "100 times tea is too much,      100 times tea is too much");
}

#[test]
fn a_type_can_be_printed() {
    let place = problems::place(2, 3);
    assert_eq!((place.to_string(), format!("{:<5}|", Place { line: 1, column: 2 })), ("2:3".into(), "1:2  |".into()));
}
