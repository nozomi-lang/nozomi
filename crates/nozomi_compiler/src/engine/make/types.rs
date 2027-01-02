//! How a value of each type looks: which are small, which are nodes, and the forms.

use super::super::ends::Ends;
use super::super::types::{Case, Form, FormId, Named, Own};
use super::super::value::{ERR, NONE, OK, SOME};
use super::{Made, Maker};
use crate::core::{Ty, TypeDef, TypeKind};
use crate::dyn_traits::is_dyn;
use nozomi_syntax::table::{HashSet, New};

impl Ty {
    /// The type behind one borrow, if it is one.
    pub(super) fn strip_one(&self) -> &Ty {
        match self {
            Ty::Ref(t) | Ty::RefMut(t) => t,
            t => t,
        }
    }
}

impl<'p> Maker<'p> {
    /// Is a `&` of this the value itself? Nobody can change it while it is borrowed, and a copy
    /// needs no memory.
    pub(super) fn is_small(&mut self, ty: &Ty) -> bool {
        match ty {
            Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Ref(_) | Ty::RefMut(_) => true,
            Ty::Fn(..) | Ty::Stored(_) | Ty::Ptr(..) => true,
            Ty::Option(t) => self.is_bare(ty) && self.is_small(t),
            Ty::Named(name, _) if is_dyn(name) => true,
            Ty::Named(..) => match self.program.types.get(ty) {
                Some(TypeDef { kind: TypeKind::Enum(variants), drop: None, .. }) => {
                    variants.iter().all(|v| v.fields.is_empty())
                }
                _ => false,
            },
            _ => false,
        }
    }

    /// Can what is small stay where it is taken from? A `fun` can have a value whose end somebody
    /// sees.
    pub(super) fn stays(&mut self, ty: &Ty) -> bool {
        self.is_small(ty) && !self.runs_code(ty)
    }

    /// Does the place that a value of this type is taken from still have it?
    pub(super) fn is_copied(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Lanes(..) => true,
            Ty::Option(t) => self.is_copied(t),
            Ty::Tuple(ts) => ts.iter().all(|t| self.is_copied(t)),
            ty => crate::constants::is_copy(ty, self.program),
        }
    }

    /// Is a `Some` of this Option only what is in it?
    pub(super) fn is_bare(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Option(t) if !self.can_be_empty(t))
    }
    fn can_be_empty(&self, ty: &Ty) -> bool {
        match ty {
            // A pointer can be null.
            Ty::Unit | Ty::Ptr(..) => true,
            Ty::Option(_) => self.is_bare(ty),
            // It can be the value itself.
            Ty::Ref(t) => self.can_be_empty(t),
            _ => false,
        }
    }

    /// Does the type contain itself, or can the program see how it ends?
    pub(super) fn is_node(&mut self, ty: &Ty) -> bool {
        if self.ends_of(ty) != Ends::Quietly {
            return true;
        }
        if !matches!(ty, Ty::Named(..)) {
            return false;
        }
        if let Some(known) = self.nodes.get(ty) {
            return *known;
        }

        let (mut seen, mut left) = (HashSet::new(), vec![ty]);
        let mut found = false;

        while let Some(t) = left.pop() {
            for part in self.program.fields(t).into_iter().map(|f| &f.ty) {
                self.each_named(part, &mut |named| {
                    found |= named == ty;

                    if seen.insert(named) {
                        left.push(named);
                    }
                });
            }
        }

        self.nodes.insert(ty.clone(), found);
        found
    }
    /// The structs and enums that a value of this type has in it, without going into them.
    fn each_named<'t>(&self, ty: &'t Ty, f: &mut dyn FnMut(&'t Ty)) {
        match ty {
            Ty::Named(..) => f(ty),
            Ty::Ref(_) | Ty::RefMut(_) | Ty::Ptr(..) | Ty::Fn(..) => {}
            ty => ty.inside().for_each(|t| self.each_named(t, f)),
        }
    }

    /// Has a type of the program an `impl Clone`?
    pub(super) fn a_type_has_its_own_clone(&self) -> bool {
        let is_own = |ty: &Ty| matches!(ty, Ty::Named(name, _) if !crate::link::is_of_library(name));
        self.program.types.iter().any(|def| def.clone.is_some() && is_own(&def.ty))
    }

    /// The number of a field.
    pub(super) fn field(&self, of: &Ty, name: &str) -> Made<u32> {
        let of = of.strip();

        if let Ty::Tuple(_) = of {
            return name.parse().map_err(|_| format!("the field `{name}`"));
        }

        match self.program.types.get(of).map(|def| &def.kind) {
            Some(TypeKind::Struct(fields)) => fields.iter().position(|f| f.name == name).map(|i| i as u32),
            _ => None,
        }
        .ok_or_else(|| format!("the field `{name}` of a `{of}`"))
    }

    /// The number of a variant.
    pub(super) fn tag(&self, of: &Ty, name: &str) -> Made<u32> {
        match (of, name) {
            (Ty::Option(_), "None") => return Ok(NONE),
            (Ty::Option(_), "Some") => return Ok(SOME),
            (Ty::Result(..), "Ok") => return Ok(OK),
            (Ty::Result(..), "Err") => return Ok(ERR),
            _ => {}
        }

        match self.program.types.get(of).map(|def| &def.kind) {
            Some(TypeKind::Enum(variants)) => variants.iter().position(|v| v.name == name).map(|i| i as u32),
            _ => None,
        }
        .ok_or_else(|| format!("the variant `{name}` of a `{of}`"))
    }

    /// The form for the bytes of a text is always there.
    pub(super) fn byte(&mut self) {
        let form = self.form(&Ty::Int("u8"));
        debug_assert_eq!(form, Ok(super::super::types::BYTE));
    }

    /// The number of the form for this type. A type that the engine doesn't have yet is refused.
    pub(super) fn form(&mut self, ty: &Ty) -> Made<FormId> {
        if let Some(id) = self.form_ids.get(ty) {
            return Ok(*id);
        }

        // It can contain itself.
        let id = self.forms.len() as FormId;
        self.forms.push(Form::Unit);
        self.form_ids.insert(ty.clone(), id);

        let form = match ty {
            Ty::Unit => Form::Unit,
            Ty::Bool => Form::Bool,
            Ty::Char => Form::Char,
            Ty::Int(_) => Form::Int(self.width(ty)?),
            Ty::Float("f32") => Form::Single,
            Ty::Float(_) => Form::Float,
            Ty::Str | Ty::Error => Form::Text,
            Ty::Named(name, _) if name == crate::link::CORE_STRING => Form::Text,
            // A `&` of a pointer is the pointer itself, and this is the place of one.
            Ty::RefMut(t) if matches!(**t, Ty::Ptr(..)) => Form::Lent(self.form(&Ty::Ref(t.clone()))?),
            Ty::Ref(t) | Ty::RefMut(t) => Form::Lent(self.form(t)?),
            Ty::Vector(t) => Form::List(self.form(t)?),
            Ty::Lanes(of, _) => Form::List(self.form(&super::lanes::type_of(of))?),
            // An entry would end with its value.
            Ty::Map(k, v) if self.runs_code(k) && self.runs_code(v) => return Err(format!("the end of a `{ty}`")),
            Ty::Map(k, v) => Form::Map(self.form(k)?, self.form(v)?),
            Ty::Range(t) => Form::Range(self.form(t)?),
            Ty::Tuple(ts) => Form::Tuple(ts.iter().map(|t| self.form(t)).collect::<Made<_>>()?),
            Ty::Option(t) if self.is_bare(ty) => Form::Bare(self.form(t)?),
            Ty::Option(t) => {
                let some = self.form(t)?;
                Form::Enum(vec![case("None", None), case("Some", Some(some))], Own::default())
            }
            Ty::Result(t, e) => {
                let (ok, error) = (self.form(t)?, self.form(e)?);
                Form::Enum(vec![case("Ok", Some(ok)), case("Err", Some(error))], Own::default())
            }
            Ty::Named(name, _) if is_dyn(name) => {
                let of = self.dyn_type(ty)?.impls.iter().map(|(of, _)| self.form(of));
                Form::Dyn(of.collect::<Made<_>>()?)
            }
            Ty::Named(..) => self.named(ty)?,
            Ty::Atomic(t) => Form::Atomic(self.form(t)?),
            Ty::Fn(..) | Ty::Stored(_) => Form::Fun,
            Ty::Lazy(t) => self.form(t).map(|_| Form::Walk)?,
            Ty::Ptr(..) => Form::Pointer,
            ty => return Err(format!("the type `{ty}`")),
        };

        self.forms[id as usize] = form;
        Ok(id)
    }

    fn named(&mut self, ty: &Ty) -> Made<Form> {
        let def = self.program.types.get(ty).ok_or_else(|| format!("the type `{ty}`"))?;
        let Ty::Named(name, _) = ty else { unreachable!("just seen") };

        let is_duration = crate::link::is_duration(name);
        let name = crate::link::short_name(name).to_string();
        let own = |maker: &mut Self, f: &'p Option<String>| f.as_ref().map(|f| maker.function(f));
        let own =
            Own { clone: own(self, &def.clone), eq: own(self, &def.eq), cmp: own(self, &def.cmp), is_copied: def.copy };

        Ok(match &def.kind {
            TypeKind::Struct(fields) => {
                let fields = fields.iter().map(|f| Ok((f.name.clone(), self.form(&f.ty)?)));
                let fields = fields.collect::<Made<_>>()?;
                Form::Struct(Named { name, fields, own, collection: def.collection, is_duration })
            }
            TypeKind::Enum(variants) => {
                let mut cases = Vec::new();

                for v in variants {
                    let fields = v.fields.iter().map(|f| Ok((f.name.clone(), self.form(&f.ty)?)));
                    let fields = fields.collect::<Made<_>>()?;
                    cases.push(Case { name: v.name.clone(), is_record: v.record, fields });
                }

                Form::Enum(cases, own)
            }
        })
    }

    /// For each form: does a type in it have a function of its own for something, and is a borrow
    /// of it the value itself?
    pub(super) fn facts(&mut self) -> (Vec<bool>, Vec<bool>) {
        let has = |own: &Own| own.clone.is_some() || own.eq.is_some() || own.cmp.is_some();
        let parts = |form: &Form| -> Vec<FormId> {
            match form {
                Form::Lent(of) | Form::List(of) | Form::Range(of) | Form::Bare(of) => vec![*of],
                Form::Map(k, v) => vec![*k, *v],
                Form::Tuple(of) => of.clone(),
                Form::Struct(of) => of.fields.iter().map(|f| f.1).collect(),
                Form::Enum(cases, _) => cases.iter().flat_map(|c| &c.fields).map(|f| f.1).collect(),
                _ => vec![],
            }
        };
        let mut has_own: Vec<bool> = self
            .forms
            .iter()
            .map(|form| match form {
                Form::Struct(of) => has(&of.own),
                Form::Enum(_, own) => has(own),
                _ => false,
            })
            .collect();

        while has_own.contains(&true) {
            let mut is_done = true;

            for (i, form) in self.forms.iter().enumerate() {
                if !has_own[i] && parts(form).iter().any(|of| has_own[*of as usize]) {
                    (has_own[i], is_done) = (true, false);
                }
            }

            if is_done {
                break;
            }
        }

        let mut is_small = vec![false; self.forms.len()];

        for (ty, id) in self.form_ids.clone() {
            is_small[id as usize] = self.is_small(&ty);
        }

        (has_own, is_small)
    }
}

fn case(name: &str, field: Option<FormId>) -> Case {
    Case { name: name.into(), is_record: false, fields: field.into_iter().map(|f| ("0".into(), f)).collect() }
}
