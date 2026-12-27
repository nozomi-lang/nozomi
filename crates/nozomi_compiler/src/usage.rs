//! What a program says about its arguments. A built program has it as finished text.

use crate::arguments::dashed;

/// A parameter of `main`.
pub struct Parameter<'a> {
    pub name: &'a str,
    pub docs: &'a str,
    pub is_flag: bool,
    pub has_default: bool,
    /// A flag that takes no value.
    pub is_switch: bool,
}

pub fn usage(parameters: &[Parameter]) -> String {
    let mut text = String::from("usage: main");

    for p in parameters {
        text.push_str(&match (p.is_flag, p.has_default) {
            (true, true) => format!(" [{}]", dashed(p.name)),
            (true, false) => format!(" {} VALUE", dashed(p.name)),
            _ => format!(" {}", p.name.to_uppercase()),
        });
    }

    text
}

/// What `--help` prints. `about` is what the docs of `main` say.
pub fn help(about: &str, parameters: &[Parameter]) -> String {
    let mut text = usage(parameters);

    if !about.is_empty() {
        text = format!("{about}\n\n{text}");
    }

    if parameters.iter().all(|p| p.docs.is_empty()) {
        return text;
    }

    let written = |p: &Parameter| match (p.is_flag, p.is_switch) {
        (true, true) => dashed(p.name),
        (true, false) => format!("{} VALUE", dashed(p.name)),
        _ => p.name.to_uppercase(),
    };
    let width = parameters.iter().map(|p| written(p).chars().count()).max().unwrap_or(0);
    text.push('\n');

    for p in parameters {
        // Each line of the docs starts at the same place.
        let docs = p.docs.replace('\n', &format!("\n{:width$}", "", width = width + 4));
        let line = format!("\n  {:width$}  {docs}", written(p));
        text.push_str(line.trim_end());
    }

    text
}
