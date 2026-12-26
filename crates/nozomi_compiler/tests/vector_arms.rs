//! `match` on a Vector with patterns from both ends: the checker says the
//! same about missing and unreachable arms as trying every short Vector does.

use nozomi_compiler::check::check_file;
use nozomi_compiler::link::link;

/// `before` and `after` of `..`, with `None` for `_`. Without `rest` all of
/// the items are in `before`.
struct Arm {
    rest: bool,
    before: Vec<Option<bool>>,
    after: Vec<Option<bool>>,
}

impl Arm {
    fn matches(&self, v: &[bool]) -> bool {
        let fixed = self.before.len() + self.after.len();
        let fits = |p: &[Option<bool>], v: &[bool]| p.iter().zip(v).all(|(p, v)| p.is_none_or(|p| p == *v));
        (if self.rest { v.len() >= fixed } else { v.len() == fixed })
            && fits(&self.before, v)
            && fits(&self.after, &v[v.len() - self.after.len()..])
    }

    fn text(&self) -> String {
        let item = |i: &Option<bool>| i.map_or("_".into(), |b| b.to_string());
        let mut items: Vec<String> = self.before.iter().map(item).collect();
        items.extend(self.rest.then(|| "..".into()));
        items.extend(self.after.iter().map(item));
        format!("[{}]", items.join(", "))
    }
}

/// `..` with up to three items at one end, one of which has to be `b`.
fn one_end() -> Vec<Arm> {
    let mut out = Vec::new();

    for len in 1..=3 {
        for at in 0..len {
            for b in [true, false] {
                let mut side = vec![None; len];
                side[at] = Some(b);
                out.push(Arm { rest: true, before: side.clone(), after: vec![] });
                out.push(Arm { rest: true, before: vec![], after: side });
            }
        }
    }

    out
}

#[test]
fn arms_from_both_ends_agree_with_every_short_vector() {
    let values: Vec<Vec<bool>> =
        (0..=8).flat_map(|n| (0..1u32 << n).map(move |bits| (0..n).map(|i| bits >> i & 1 == 1).collect())).collect();
    let ends = one_end();
    let mut source = String::new();
    let mut expected = Vec::new();
    let mut line = 1;
    let mut count = 0;

    for short in 0..=4 {
        for (i, a) in ends.iter().enumerate() {
            for b in &ends[i + 1..] {
                let lengths = (0..short).map(|n| Arm { rest: false, before: vec![None; n], after: vec![] });
                let lengths: Vec<Arm> = lengths.collect();
                let arms: Vec<&Arm> = lengths.iter().chain([a, b]).collect();
                source.push_str(&format!("let f{count} (v: &Vector<bool>) =\n  match v with\n"));
                let mut seen = vec![false; values.len()];

                for (n, arm) in arms.iter().enumerate() {
                    source.push_str(&format!("    | {} -> print \"ok\"\n", arm.text()));
                    let mut is_useful = false;

                    for (v, seen) in values.iter().zip(&mut seen) {
                        is_useful |= !*seen && arm.matches(v);
                        *seen |= arm.matches(v);
                    }

                    if !is_useful {
                        expected.push(("unreachable-arm", line + 2 + n));
                    }
                }

                if seen.contains(&false) {
                    expected.push(("non-exhaustive", line + 1));
                }

                line += 2 + arms.len();
                count += 1;
            }
        }
    }

    source.push_str("let main () =\n  f0 []\n");

    let linked = link("vector_arms.nz", &source);
    assert!(linked.errors.is_empty());
    let mut got: Vec<(&str, usize)> =
        check_file(&linked.file).iter().map(|e| (e.code, source[..e.span.start].matches('\n').count() + 1)).collect();
    got.sort_by_key(|e| e.1);
    expected.sort_by_key(|e| e.1);
    let wrong = got.iter().zip(&expected).find(|(g, e)| g != e);
    assert!(wrong.is_none() && got.len() == expected.len(), "first difference: {wrong:?}");
}
