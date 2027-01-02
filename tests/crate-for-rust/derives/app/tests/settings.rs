//! The type has the derives of a Rust crate, and their attributes.

use settings::Settings;

#[test]
fn json() {
    let text = r#"{"userName":"ada","next":{"userName":"bob","maxSize":3,"lines":["a"]}}"#;
    let settings = settings::read(text).unwrap();
    let bob = Settings { user_name: "bob".into(), max_size: 3, lines: vec!["a".into()], next: None };
    // `usual_lines` is a function of the program.
    let lines = vec!["tea".to_string()];
    assert_eq!(settings, Settings { user_name: "ada".into(), max_size: 0, lines, next: Some(Box::new(bob)) });
    assert!(!serde_json::to_string(&settings).unwrap().contains("tea"));
    let bob = settings.next.unwrap();
    assert_eq!(serde_json::to_string(&bob).unwrap(), r#"{"userName":"bob","maxSize":3,"lines":["a"],"next":null}"#);
    assert_eq!(settings::read("{").unwrap_err(), "EOF while parsing an object at line 1 column 1");
}

#[test]
fn an_error_that_cannot_be_copied() {
    let error = settings::load("{").unwrap_err();
    assert_eq!(error.to_string(), "these aren't settings");
    let cause = std::error::Error::source(&error).unwrap();
    assert_eq!(cause.to_string(), "EOF while parsing an object at line 1 column 1");
}
