use std::io::Write;

fn main() {
    let files = std::env::args().skip(1);
    let text: String = files.map(|file| std::fs::read_to_string(file).unwrap()).collect();
    let mut html = String::with_capacity(text.len() * 3 / 2);
    pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new(&text));
    std::io::stdout().write_all(html.as_bytes()).unwrap();
}
