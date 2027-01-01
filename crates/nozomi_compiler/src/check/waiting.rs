//! `std/core` is a part of each program, and most programs use little of it. So its functions
//! wait, and lowering has the ones checked that it comes to.

use super::names::refs_fn;
use super::*;
use crate::link::{core_file_of, core_files_used_by};
use crate::steps::step;

/// Where the numbers of new types and type parameters start.
#[derive(Default)]
pub(super) struct Given {
    pub(super) vars: usize,
    pub(super) params: usize,
}

impl<'a> Checker<'a> {
    fn file_in_core(&self, n: NodeId) -> Option<&'static str> {
        core_file_of(match n {
            NodeId::Free(i) => &self.free_fns[i].name,
            NodeId::Method(i) => &self.method_defs[i].0,
            NodeId::Default(_) => return None,
        })
    }

    /// The functions to check now. The others wait.
    pub(super) fn without_waiting(&mut self, nodes: Vec<NodeId>) -> Vec<NodeId> {
        if !self.core_waits {
            return nodes;
        }

        let (waiting, now): (Vec<_>, Vec<_>) = nodes.into_iter().partition(|n| self.file_in_core(*n).is_some());
        let mut names = Vec::new();
        let mut members = Vec::new();

        for &n in &waiting {
            let def = self.node_def(n);
            self.waiting.insert(def, n);
            self.waiting_by_name.entry(&def.name).or_default().push(n);
        }

        // Json and Pool use a part of it themselves.
        for &n in &now {
            refs_fn(self.node_def(n), &mut names, &mut members);
        }

        let files: HashSet<&str> = names.iter().filter_map(|name| core_file_of(name)).collect();
        let used = self.waiting_ones(&names, if files.is_empty() { &[] } else { &members }, &files);
        self.in_order(self.with_their_calls(used).into_iter().chain(now).collect())
    }

    /// The functions with these names, and the methods with these in one of the files.
    fn waiting_ones(&self, names: &[String], members: &[String], files: &HashSet<&str>) -> Vec<NodeId> {
        let with_name = |name: &String| self.waiting_by_name.get(name.as_str()).into_iter().flatten().copied();
        let functions = names.iter().flat_map(with_name).filter(|n| matches!(n, NodeId::Free(_)));
        let is_member = |n: &NodeId| {
            matches!(n, NodeId::Method(_)) && self.file_in_core(*n).is_some_and(|file| files.contains(file))
        };
        let methods = members.iter().flat_map(with_name).filter(is_member);
        functions.chain(methods).filter(|n| !self.checked.contains(n)).collect()
    }

    /// These, and all that they can call.
    fn with_their_calls(&self, mut found: Vec<NodeId>) -> Vec<NodeId> {
        let mut seen: HashSet<NodeId> = found.iter().copied().collect();
        let mut i = 0;

        while let Some(&n) = found.get(i) {
            let (mut names, mut members) = (Vec::new(), Vec::new());
            refs_fn(self.node_def(n), &mut names, &mut members);
            let files = core_files_used_by(self.file_in_core(n).expect("it waits"));
            let called = self.waiting_ones(&names, &members, &files);
            found.extend(called.into_iter().filter(|n| seen.insert(*n)));
            i += 1;
        }

        found
    }

    /// The order of a check of all of them.
    fn in_order(&self, mut nodes: Vec<NodeId>) -> Vec<NodeId> {
        nodes.sort_by_key(|n| match n {
            NodeId::Free(i) => (0, *i),
            NodeId::Method(i) => (1, *i),
            NodeId::Default(i) => (2, *i),
        });
        nodes
    }

    pub(super) fn is_waiting(&self, n: NodeId) -> bool {
        self.waiting.contains_key(&(self.node_def(n) as *const _)) && !self.checked.contains(&n)
    }

    pub(super) fn check_all(&mut self, nodes: Vec<NodeId>) {
        let groups = if nodes.len() == 1 { vec![nodes.clone()] } else { self.sccs(&nodes, self.library) };
        self.now = nodes;

        for group in groups {
            if !group.iter().all(|n| self.checked.contains(n)) {
                self.check_group(&group);
            }
        }
    }
}

impl<'a> Typed<'a> {
    /// The type of a function of `std/core` that still waits, if all of it is written.
    pub(crate) fn give_if_written(&mut self, def: *const FnDef) {
        let Some(c) = &self.waiting else { return };
        let Some(ty) = c.waiting.get(&def).map(|n| &c.node_ty[n].ty).filter(|t| !c.has_open(t)) else { return };
        self.fns.insert(def, c.zonk(ty));
    }

    /// Has a function of `std/core` checked, unless it is already.
    pub(crate) fn check_if_waiting(&mut self, def: *const FnDef) {
        let Some(mut c) = self.waiting.take() else { return };

        if let Some(&n) = c.waiting.get(&def).filter(|n| !c.checked.contains(n)) {
            step("late check", || {
                let nodes = c.in_order(c.with_their_calls(vec![n]));
                c.check_all(nodes);
                c.finish_all();
                let errors = std::mem::take(&mut c.errors);
                // The functions that are left out can say them again.
                debug_assert!(errors.is_empty() || !self.left_out.is_empty(), "{errors:?}");
                c.give_types(self);
                let now = std::mem::take(&mut c.now);
                c.give_signatures(&now, self);
            });
        }

        self.waiting = Some(c);
    }
}
