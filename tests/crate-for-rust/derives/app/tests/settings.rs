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
