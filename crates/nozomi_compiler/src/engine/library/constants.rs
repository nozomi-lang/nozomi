//! The constants that take some work.

use super::super::run::{Machine, Out};
use super::super::steps::{Do, Kept, Step};
use super::super::value::{another_type, Value};
use super::Gives;

/// A borrow of one, which is worked out if this is its first use.
pub fn constant(m: &mut Machine, of: &Do) -> Gives {
    let Step::Int(number) = of.given[0] else { another_type() };
    let code = m.code;
    let kept = &code.kept[number as usize];
    let slot = code.fixed.len() + kept.first as usize;

    if !m.made[number as usize] {
        work_out(m, kept, slot, of)?;
        m.made[number as usize] = true;
    }

    Ok(if kept.is_small { m.stack[slot].copy() } else { m.lend_slot(slot as u32) })
}

#[cold]
#[inline(never)]
fn work_out(m: &mut Machine, kept: &Kept, slot: usize, of: &Do) -> Result<(), Out> {
    let base = std::mem::replace(&mut m.base, slot);
    let value = kept.value.value(m);
    m.base = base;

    // Its steps know only the use that they were made for, and another one can run first.
    if let Some(error) = m.stopped.as_mut().filter(|error| error.span == m.code.places[kept.at as usize]) {
        error.span = m.code.places[of.at as usize].clone();
    }

    let value = value?;

    if !kept.needs_slots {
        m.stack[slot..slot + kept.slots as usize].fill_with(Value::default);
    }

    m.stack[slot] = value;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::build::check_to_run;
    use crate::engine::run::STEPS;
    use crate::world::{Output, World};

    /// How many steps the program takes that does this so many times.
    fn steps(constant: &str, used: &str, times: usize) -> usize {
        let source = format!(
            "{constant}\n\nlet main () =\n  let mut sum = 0usize\n  for i in 0usize..{times}\n    {used}\n  print sum\n"
        );
        let Ok(checked) = check_to_run("main.nz", &source, false) else { panic!("this is right:\n{source}") };
        let engine = checked.engine.expect("the engine has all of it");
        STEPS.set(0);
        let (result, out) = engine.run(World::new(vec![], Output::Capture(String::new())));
        assert!(result.is_ok() && matches!(out, Output::Capture(text) if text.ends_with('\n')), "{source}");
        STEPS.get()
    }

    /// A constant with 1,000 items is made once, and each further use only looks at it.
    #[test]
    fn a_constant_is_made_once() {
        let constants = [
            "const S = (0usize..1000).map (fun n -> n * 2) |> .collect",
            "const FIRST = (0usize..1000).map (fun n -> n + 1) |> .collect\n\
             const S = FIRST.filter (fun n -> n > 0) |> .collect",
            &format!("const S = {:?}", (0..1000).map(|n| n * 2).collect::<Vec<usize>>()).replace("[0,", "[0usize,"),
        ];
        let uses = [
            "sum += S[i % 1000]",
            "sum += S.len",
            "if S.any fun n -> n == 4 then sum += 1",
            "if let Some n = S.get 3 then sum += n",
            "if S.first == Some 1 then sum += 1",
            "sum += S[1..3].len",
            "sum += S.iter |> .take 2 |> .sum",
            "for n in S\n      break if n > 2\n      sum += n",
            "for n in &S\n      break if n > 2\n      sum += n",
            "sum += (fun (all: &Vector<usize>) -> all.len) &S",
            "const LATER = S.map (fun n -> n + 1) |> .collect\n    sum += LATER[3]",
        ];

        for constant in constants {
            for used in uses {
                let [few, many] = [100, 10_000].map(|times| steps(constant, used, times));
                let each = (many - few) / 9_900;
                assert!(few > 100 && each < 50, "each `{used}` takes {each} steps with `{:.60}`", constant);
            }
        }
    }

    /// What only the program can work out is made when it starts, also if nothing uses it.
    #[test]
    fn a_constant_from_the_start_is_not_made_again() {
        let constant = "const S = (0usize..1000).map (fun n -> n * 2) |> .collect";
        let [unused, used] = ["sum += i", "sum += S[i]"].map(|used| steps(constant, used, 3));
        assert!(unused > 1000 && used < unused + 50, "{unused} steps without a use, {used} with one");
    }
}
