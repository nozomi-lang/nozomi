// What the arguments of a program say. `nozomi run` uses this file, and a
// built program has it as a module, so both read them alike.

/// A parameter of `main`: its name, and whether it is a flag, has a default
/// and is a switch, which takes no value.
pub type Parameter<'a> = (&'a str, bool, bool, bool);

pub struct Given {
    pub positional: Vec<String>,
    /// The value of each flag, but none for a switch.
    pub flags: Vec<(String, Option<String>)>,
}

pub fn usage(parameters: &[Parameter]) -> String {
    let mut text = String::from("usage: main");

    for &(name, is_flag, has_default, _) in parameters {
        text.push_str(&match (is_flag, has_default) {
            (true, true) => format!(" [{}]", dashed(name)),
            (true, false) => format!(" {} VALUE", dashed(name)),
            _ => format!(" {}", name.to_uppercase()),
        });
    }

    text
}

/// If the arguments don't fit, what to print.
pub fn read(parameters: &[Parameter], arguments: Vec<String>) -> Result<Given, String> {
    if arguments.iter().take_while(|a| *a != "--").any(|a| a == "--help") {
        return Err(usage(parameters));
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
        let Some(&(.., is_switch)) = parameters.iter().find(|p| p.1 && p.0 == name) else {
            return Err(format!("{}\n{}", unknown(parameters, &argument), usage(parameters)));
        };
        let value = if is_switch { None } else { left.next() };

        if value.is_none() && !is_switch {
            return Err(format!("`{argument}` needs a value\n{}", usage(parameters)));
        }

        given.flags.push((name, value));
    }

    Ok(given)
}

fn unknown(parameters: &[Parameter], argument: &str) -> String {
    let (written, value) = argument.split_once('=').unwrap_or((argument, ""));
    let flags = parameters.iter().filter(|p| p.1).map(|p| (distance(written, &dashed(p.0)), p));
    let near = flags.filter(|(distance, _)| *distance <= 2 && distance * 2 <= written.len() - 2).min();

    let hint = match near {
        Some((_, &(name, .., false))) if !value.is_empty() => format!(": did you mean `{} {value}`?", dashed(name)),
        Some((_, &(name, ..))) => format!(": did you mean `{}`?", dashed(name)),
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
