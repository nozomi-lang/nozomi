use serde_json::json;

/// A macro stays in Rust, and a function around it is for Nozomi.
pub fn answer(name: &str, count: u32, tags: &[String]) -> String {
    json!({ "name": name, "count": count, "tags": tags }).to_string()
}
