// What the arguments of a program say. `nozomi run` uses this file, and a
// built program has it as a module, so both read them alike.

/// A parameter of `main`.
pub struct Parameter<'a> {
    pub name: &'a str,
    pub docs: &'a str,
    pub is_flag: bool,
    pub has_default: bool,
    /// A flag that takes no value.
    pub is_switch: bool,
}

/// Why the program doesn't run: it was asked for help, or the arguments don't fit.
pub struct Stop {
    pub text: String,
    pub is_help: bool,
}

impl From<String> for Stop {
    fn from(text: String) -> Stop {
        Stop { text, is_help: false }
    }
}

pub struct Given {
    pub positional: Vec<String>,
    /// The value of each flag, but none for a switch.
    pub flags: Vec<(String, Option<String>)>,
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
fn help(about: &str, parameters: &[Parameter]) -> String {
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

/// If the arguments don't fit, what to print.
pub fn read(about: &str, parameters: &[Parameter], arguments: Vec<String>) -> Result<Given, Stop> {
    if arguments.iter().take_while(|a| *a != "--").any(|a| a == "--help") {
        return Err(Stop { text: help(about, parameters), is_help: true });
    }

    let mut given = Given { positional: Vec::new(), flags: Vec::new() };
    let mut left = arguments.into_iter();

    while let Some(argument) = left.next() {
        if argument == "--" {
            given.positional.extend(left);
            break;
        }

        let Some(name) = argument.strip_prefix("--") else {
            given.positional.push(argument);
            continue;
        };
        let name = name.replace('-', "_");
        let Some(p) = parameters.iter().find(|p| p.is_flag && p.name == name) else {
            return Err(format!("{}\n{}", unknown(parameters, &argument), usage(parameters)).into());
        };
        let value = if p.is_switch { None } else { left.next() };

        if value.is_none() && !p.is_switch {
            return Err(format!("`{argument}` needs a value\n{}", usage(parameters)).into());
        }

        given.flags.push((name, value));
    }

    Ok(given)
}

fn unknown(parameters: &[Parameter], argument: &str) -> String {
    let (written, value) = argument.split_once('=').unwrap_or((argument, ""));
    let flags = parameters.iter().filter(|p| p.is_flag).map(|p| (distance(written, &dashed(p.name)), p));
    let near = flags.filter(|(distance, _)| *distance <= 2 && distance * 2 <= written.len() - 2);

    let hint = match near.min_by_key(|(distance, p)| (*distance, p.name)) {
        Some((_, p)) if !p.is_switch && !value.is_empty() => {
            format!(": did you mean `{} {value}`?", dashed(p.name))
        }
        Some((_, p)) => format!(": did you mean `{}`?", dashed(p.name)),
        None => String::new(),
    };

    format!("there is no flag `{argument}`{hint}")
}

fn dashed(name: &str) -> String {
    format!("--{}", name.replace('_', "-"))
}

/// How many letters to change, add or remove to make `a` out of `b`.
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut before: Vec<usize> = (0..=b.len()).collect();

    for (i, x) in a.chars().enumerate() {
        let mut row = vec![i + 1];

        for (j, y) in b.iter().enumerate() {
            let changed = before[j] + usize::from(x != *y);
            row.push(changed.min(before[j + 1] + 1).min(row[j] + 1));
        }

        before = row;
    }

    before[b.len()]
}
