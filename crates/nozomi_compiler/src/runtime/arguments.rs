// What the arguments of a program say. `nozomi run` uses this file, and a
// built program has it as a module, so both read them alike.

/// A `~name` of `main`.
pub struct Flag<'a> {
    pub name: &'a str,
    /// It takes no value.
    pub is_switch: bool,
}

/// What a program says about its arguments. See `usage.rs`.
pub struct Texts<'a> {
    /// The docs of `main`.
    pub about: &'a str,
    /// The parameters, which come after the name of the program.
    pub usage: &'a str,
    /// The docs of the parameters.
    pub help: &'a str,
}

impl Texts<'_> {
    pub fn usage(&self, program: &str) -> String {
        format!("usage: {program}{}", self.usage)
    }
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

/// If the arguments don't fit, what to print.
pub fn read(program: &str, texts: &Texts, flags: &[Flag], arguments: Vec<String>) -> Result<Given, Stop> {
    read_any::<true>(program, texts, flags, arguments)
}

/// The same for a program without flags, which is smaller with it.
pub fn read_without_flags(program: &str, texts: &Texts, arguments: Vec<String>) -> Result<Given, Stop> {
    read_any::<false>(program, texts, &[], arguments)
}

fn read_any<const HAS_FLAGS: bool>(
    program: &str,
    texts: &Texts,
    flags: &[Flag],
    arguments: Vec<String>,
) -> Result<Given, Stop> {
    if arguments.iter().take_while(|a| *a != "--").any(|a| a == "--help") {
        let about = if texts.about.is_empty() { "" } else { "\n\n" };
        let text = format!("{}{about}{}{}", texts.about, texts.usage(program), texts.help);
        return Err(Stop { text, is_help: true });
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
        let usage = texts.usage(program);

        if !HAS_FLAGS {
            return Err(format!("there is no flag `{argument}`\n{usage}").into());
        }

        let name = name.replace('-', "_");
        let Some(flag) = flags.iter().find(|flag| flag.name == name) else {
            return Err(format!("there is no flag `{argument}`{}\n{usage}", near(flags, &argument)).into());
        };
        let value = if flag.is_switch { None } else { left.next() };

        if value.is_none() && !flag.is_switch {
            return Err(format!("`{argument}` needs a value\n{usage}").into());
        }

        given.flags.push((name, value));
    }

    Ok(given)
}

/// The flag that was probably meant.
fn near(flags: &[Flag], argument: &str) -> String {
    let (written, value) = argument.split_once('=').unwrap_or((argument, ""));
    let flags = flags.iter().map(|flag| (distance(written, &dashed(flag.name)), flag));
    let near = flags.filter(|(distance, _)| *distance <= 2 && distance * 2 <= written.len() - 2);

    match near.min_by_key(|(distance, flag)| (*distance, flag.name)) {
        Some((_, flag)) if !flag.is_switch && !value.is_empty() => {
            format!(": did you mean `{} {value}`?", dashed(flag.name))
        }
        Some((_, flag)) => format!(": did you mean `{}`?", dashed(flag.name)),
        None => String::new(),
    }
}

pub fn dashed(name: &str) -> String {
    format!("--{}", name.replace('_', "-"))
}

/// How many letters to change, add, remove or swap with the next one to make `a` out of `b`.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows: Vec<Vec<usize>> = vec![(0..=b.len()).collect()];

    for i in 0..a.len() {
        let mut row = vec![i + 1];

        for j in 0..b.len() {
            let changed = rows[i][j] + usize::from(a[i] != b[j]);
            let mut least = changed.min(rows[i][j + 1] + 1).min(row[j] + 1);

            if i > 0 && j > 0 && a[i] == b[j - 1] && a[i - 1] == b[j] {
                least = least.min(rows[i - 1][j - 1] + 1);
            }

            row.push(least);
        }

        rows.push(row);
    }

    rows[a.len()][b.len()]
}
