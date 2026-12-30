//! Values that have to stay on one thread.
//!
//! A socket, a future and a raw pointer lead to what belongs to the thread that made them. All
//! other values of Nozomi can go to another thread. A Rust type says so with `Send`, and with
//! `Sync` if threads can share it. An `Rc` has neither: it counts without a lock.

use crate::core::{Program, Ty, TypeKind};
use crate::link::MUTEX;

#[derive(Clone, Copy, PartialEq)]
pub enum Need {
    /// Another thread gets it.
    Send,
    /// Threads use it at the same time.
    Sync,
}

/// The type in this one that doesn't allow it.
pub fn stays(p: &Program, t: &Ty, need: Need) -> Option<Ty> {
    stays_in(p, t, need, &mut Vec::new())
}

fn stays_in(p: &Program, t: &Ty, need: Need, seen: &mut Vec<(Ty, bool)>) -> Option<Ty> {
    let mut any = |types: &[&Ty], need| types.iter().find_map(|t| stays_in(p, t, need, seen));

    match t {
        Ty::Ref(t) => any(&[t], Need::Sync),
        Ty::RefMut(t) | Ty::Vector(t) | Ty::Option(t) => any(&[t], need),
        Ty::Map(a, b) | Ty::Result(a, b) => any(&[a, b], need),
        Ty::Tuple(ts) => any(&ts.iter().collect::<Vec<_>>(), need),
        Ty::Future(_) | Ty::Tasks(_) | Ty::Lazy(_) | Ty::Ptr(..) => Some(t.clone()),
        Ty::Named(n, args) if n.starts_with("Rust.") => {
            let known = p.crates.types.get(n)?;
            let on = if need == Need::Send { &known.send } else { &known.sync };

            if on.never {
                return Some(t.clone());
            }

            let needing = |all: &[bool]| args.iter().zip(all).filter(|(_, n)| **n).map(|a| a.0).collect::<Vec<_>>();
            any(&needing(&on.send_if), Need::Send).or_else(|| any(&needing(&on.sync_if), Need::Sync))
        }
        // One thread at a time has what is in it.
        Ty::Named(n, args) if MUTEX.contains(&n.as_str()) => any(&args.iter().collect::<Vec<_>>(), Need::Send),
        Ty::Named(n, args) if crate::link::owns_items(n) => any(&args.iter().collect::<Vec<_>>(), need),
        Ty::Named(..) => {
            let key = (t.clone(), need == Need::Send);

            if seen.contains(&key) {
                return None;
            }

            seen.push(key);
            let fields: Vec<&Ty> = match &p.types.get(t)?.kind {
                TypeKind::Struct(fields) => fields.iter().map(|f| &f.ty).collect(),
                TypeKind::Enum(variants) => variants.iter().flat_map(|v| &v.fields).map(|f| &f.ty).collect(),
            };

            if fields.iter().any(|t| matches!(t, Ty::Ptr(..))) {
                return Some(t.clone());
            }

            fields.into_iter().find_map(|t| stays_in(p, t, need, seen))
        }
        _ => None,
    }
}
