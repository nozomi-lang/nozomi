// It is Rust's own crate, so this is as short. Nozomi compiles it with `rustc`, and the first
// build takes as long as in Rust.
use serde::Deserialize;

#[derive(Deserialize)]
struct Station {
    name: String,
    opened: u32,
}

fn main() -> serde_json::Result<()> {
    let text = r#"[{"name": "Tokyo", "opened": 1914}, {"name": "Shin-Osaka", "opened": 1964}]"#;
    let stations: Vec<Station> = serde_json::from_str(text)?;

    for station in &stations {
        println!("{} opened in {}", station.name, station.opened);
    }

    Ok(())
}
