//! `numbers: impl Iterator<Item = u32>`: a parameter that any iterator fits.

use super::*;

/// What such a parameter can ask for. For anything else, only a Vector is sure to do.
const ASKED: [&str; 5] = ["IntoIterator", "Iterator", "Send", "Sized", "Sync"];

/// The arguments of `f` that can be any iterator.
pub fn walks(f: &RustFn, inputs: &[Json], sig: &Json, data: &Json) -> Vec<Walk> {
    let generics = bounds_of(data);
    let inputs = inputs.iter().filter_map(|x| x.items().get(1)).enumerate();
    let walks = inputs.filter(|(arg, _)| matches!(&f.params[*arg], RustTy::Iter(t) if !t.holds_borrow()));

    let walk = |(arg, t): (usize, &Json)| {
        let bounds: Vec<&Json> = match t.get("generic").and_then(Json::str) {
            Some(own) => {
                let bounds = generics.iter().find(|g| g.0 == own)?.1.clone();
                let uses = uses(sig, own) + data.get("generics").map_or(0, |g| uses(g, own));
                Some(bounds).filter(|_| uses == 1)?
            }
            None => t.get("impl_trait")?.items().iter().collect(),
        };

        let is_static = is_static(&bounds);
        let fits = |b: &&Json| match bound(b) {
            Some(b) => ASKED.contains(&b.trait_.as_str()),
            None => is_static,
        };
        let is_after = |t: &RustTy| matches!(t, RustTy::Iter(_) | RustTy::Impl(_) | RustTy::Fn(..));
        let is_kept = is_static
            || f.ret.any(&is_after)
            || f.lends.iter().any(|l| l.0 == arg)
            || f.keeps.iter().any(|k| k.1 == arg)
            || f.to_threads.iter().any(|t| t.0 == arg);
        bounds.iter().all(fits).then_some(Walk { arg, is_static, is_kept })
    };

    walks.filter_map(walk).collect()
}

/// How often this mentions the type parameter `own`, apart from its bounds, its items and
/// a result such as `Zip<Self, J::IntoIter>`.
fn uses(json: &Json, own: &str) -> usize {
    let is_own = |t: &Json| t.get("generic").and_then(Json::str) == Some(own);
    let is_part = |t: &Json| t.get("qualified_path").is_some_and(|p| is_part_of(p, own));

    match json {
        Json::Array(all) => all.iter().map(|x| uses(x, own)).sum(),
        t if is_own(t) => 1,
        t if is_part(t) => 0,
        Json::Object(fields) => {
            let asked = json.get("bound_predicate").and_then(|p| Some((p.get("type")?, p.get("bounds")?)));

            match asked {
                Some((t, bounds)) if is_own(t) => uses(bounds, own),
                // `J::IntoIter: Clone`
                Some((t, _)) if is_part(t) && t.any(&|t| t.get("name").and_then(Json::str) == Some("IntoIter")) => 1,
                _ => fields.iter().map(|(_, value)| uses(value, own)).sum(),
            }
        }
        _ => 0,
    }
}
