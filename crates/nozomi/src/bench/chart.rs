//! A bar chart of one benchmark as SVG: Nozomi, and its rivals below it.

use std::fmt::Write as _;

pub struct Bar {
    pub name: String,
    pub value: f64,
    /// The value with its unit.
    pub text: String,
}

/// The rivals of one kind, with its name above them.
pub struct Section {
    pub name: &'static str,
    pub bars: Vec<Bar>,
}

struct Colors {
    strong: &'static str,
    text: &'static str,
    nozomi: &'static str,
    rival: &'static str,
}

/// GitHub shows a page on white or on nearly black. The colors of the bars stand
/// out from it by at least 3:1, and those of the text by 4.5:1.
const LIGHT: Colors = Colors { strong: "#0F172A", text: "#52617A", nozomi: "#2E5A94", rival: "#8594A8" };
const DARK: Colors = Colors { strong: "#F8FAFC", text: "#9FB0C6", nozomi: "#649FE3", rival: "#5F708C" };

const WIDTH: f64 = 760.0;
const NAMES: f64 = 140.0;
/// Room for the value at the end of the longest bar.
const VALUES: f64 = 90.0;
const ROW: f64 = 28.0;
const BAR: f64 = 20.0;

pub fn light(title: &str, nozomi: &Bar, rivals: &[Section]) -> String {
    draw(&LIGHT, title, nozomi, rivals)
}

pub fn dark(title: &str, nozomi: &Bar, rivals: &[Section]) -> String {
    draw(&DARK, title, nozomi, rivals)
}

fn draw(colors: &Colors, title: &str, nozomi: &Bar, rivals: &[Section]) -> String {
    let values = rivals.iter().flat_map(|s| &s.bars).map(|b| b.value);
    let longest = values.fold(nozomi.value, f64::max);
    let mut rows = String::new();
    let mut y = 0.0;

    let bar = |rows: &mut String, y: f64, bar: &Bar, fill: &str, text: &str, weight: &str| {
        let width = (bar.value / longest * (WIDTH - NAMES - VALUES)).max(1.0);
        let (name, value, base) = (escape(&bar.name), &bar.text, y + 15.0);
        // Square where it starts, and round where it ends.
        let (round, straight) = (width.min(4.0), width - width.min(4.0));
        let side = BAR - 2.0 * round;
        let _ = writeln!(rows, r#"    <text x="0" y="{base}" fill="{text}"{weight}>{name}</text>"#);
        let _ = writeln!(
            rows,
            r#"    <path d="M{NAMES} {y}h{straight:.1}a{round:.1} {round:.1} 0 0 1 {round:.1} {round:.1}v{side:.1}a{round:.1} {round:.1} 0 0 1 -{round:.1} {round:.1}h-{straight:.1}z" fill="{fill}"/>"#
        );
        let x = NAMES + width + 8.0;
        let _ = writeln!(rows, r#"    <text x="{x:.1}" y="{base}" fill="{text}"{weight}>{value}</text>"#);
    };

    bar(&mut rows, y, nozomi, colors.nozomi, colors.strong, r#" font-weight="600""#);
    y += ROW;

    for section in rivals {
        let (base, fill) = (y + 18.0, colors.text);
        let _ = writeln!(rows, r#"    <text x="0" y="{base}" fill="{fill}" font-size="12">{}</text>"#, section.name);
        y += ROW;

        for rival in &section.bars {
            bar(&mut rows, y, rival, colors.rival, colors.text, "");
            y += ROW;
        }
    }

    let height = y - ROW + BAR;
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" viewBox="0 0 {WIDTH} {height}" role="img">
  <title>{}</title>
  <g font-family="-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif" font-size="14">
{rows}  </g>
</svg>
"#,
        escape(title)
    )
}

/// A text for SVG and HTML.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_is_as_long_as_its_value() {
        let bar = |name: &str, value: f64| Bar { name: name.into(), value, text: format!("{value} ms") };
        let rivals = [Section { name: "own style", bars: vec![bar("a<b", 50.0), bar("slow", 200.0)] }];
        let svg = light("a & b", &bar("Nozomi", 100.0), &rivals);
        // 760 wide, less the names and the values, is 530.
        assert!(
            svg.contains("M140 0h261.0") && svg.contains("M140 56h128.5") && svg.contains("M140 84h526.0"),
            "{svg}"
        );
        assert!(svg.contains("a &amp; b") && svg.contains("a&lt;b") && svg.contains("height=\"104\""), "{svg}");
        assert_eq!(svg.matches(LIGHT.nozomi).count(), 1);
        assert!(!dark("", &bar("Nozomi", 1.0), &[]).contains(LIGHT.nozomi));
    }
}
