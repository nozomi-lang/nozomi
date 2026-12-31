//! The type has the derives of a Rust crate, and their attributes.

use settings::Settings;

#[test]
fn json() {
    let text = r#"{"userName":"ada","next":{"userName":"bob","maxSize":3}}"#;
    let settings = settings::read(text).unwrap();
    let bob = Settings { user_name: "bob".into(), max_size: 3, next: None };
    assert_eq!(settings, Settings { user_name: "ada".into(), max_size: 0, next: Some(Box::new(bob)) });
    let bob = settings.next.unwrap();
    assert_eq!(serde_json::to_string(&bob).unwrap(), r#"{"userName":"bob","maxSize":3,"next":null}"#);
    assert_eq!(settings::read("{").unwrap_err(), "EOF while parsing an object at line 1 column 1");
}

#[test]
fn an_error_that_cannot_be_copied() {
    let error = settings::load("{").unwrap_err();
    assert_eq!(error.to_string(), "these aren't settings");
    let cause = std::error::Error::source(&error).unwrap();
    assert_eq!(cause.to_string(), "EOF while parsing an object at line 1 column 1");
}
