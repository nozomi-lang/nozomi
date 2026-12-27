use std::io::Write;

fn main() {
    let files = std::env::args().skip(1);
    let text: String = files.map(|file| std::fs::read_to_string(file).unwrap()).collect();
    let mut options = comrak::Options::default();
    options.render.r#unsafe = true;
    let html = comrak::markdown_to_html(&text, &options);
    std::io::stdout().write_all(html.as_bytes()).unwrap();
}
