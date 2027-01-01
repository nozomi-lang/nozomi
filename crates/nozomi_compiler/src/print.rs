//! A compact S-expression view of the AST, for tests and `nozomi ast`.

use crate::ast::*;
use nozomi_syntax::parser::as_operator;

pub fn file(f: &File) -> String {
    f.items.iter().map(stmt).collect::<Vec<_>>().join("\n")
}

pub fn stmt(s: &Stmt) -> String {
    match s {
        Stmt::Let { pat: p, value, else_, .. } => match else_ {
            Some(e) => format!("(let {} {} else {})", pat(p), expr(value), expr(e)),
            None => format!("(let {} {})", pat(p), expr(value)),
        },
        Stmt::Fns { rec, fns } => {
            let parts: Vec<String> = fns
                .iter()
                .map(|f| {
                    let mut ps: Vec<String> = Vec::new();

                    if let Some(r) = f.receiver {
                        ps.push(match r {
                            Receiver::Ref => "&self".into(),
                            Receiver::RefMut => "&mut self".into(),
                            Receiver::Value => "self".into(),
                        });
                    }

                    if f.unit_param {
                        ps.push("()".into());
                    }

                    for p in &f.params {
                        let mut t = pat(&p.pat);

                        if p.label.is_some() {
                            t = format!("~{t}");
                        }

                        if let Some(d) = &p.default {
                            t = format!("{t}={}", expr(d));
                        }

                        ps.push(t);
                    }

                    format!("({} [{}] {})", f.name, ps.join(" "), expr(&f.body))
                })
                .collect();
            format!("({} {})", if *rec { "fn-rec" } else { "fn" }, parts.join(" "))
        }
        Stmt::Struct(s) => {
            format!("(struct {} [{}])", s.name, s.fields.iter().map(|f| f.0.clone()).collect::<Vec<_>>().join(" "))
        }
        Stmt::Enum(e) => {
            format!("(enum {} [{}])", e.name, e.variants.iter().map(|v| v.name.clone()).collect::<Vec<_>>().join(" "))
        }
        Stmt::Impl(i) => format!("(impl {})", i.items.iter().map(stmt).collect::<Vec<_>>().join(" ")),
        Stmt::Trait(t) => format!("(trait {})", t.name),
        Stmt::Const { name, value, .. } => format!("(const {name} {})", expr(value)),
        Stmt::Type(_) => "(type)".into(),
        Stmt::Extern(e) => {
            format!("(extern {} {:?} {})", e.name, e.library, e.items.iter().map(stmt).collect::<Vec<_>>().join(" "))
        }
        Stmt::Decl { kind, .. } => format!("({kind})"),
        Stmt::Mod { name, .. } => format!("(mod {name})"),
        Stmt::Use { names, .. } => {
            let paths: Vec<String> = names.iter().map(|n| n.path.join(".")).collect();
            format!("(use {})", paths.join(" "))
        }
        Stmt::Val(v) => format!("(val {}{} : {})", v.name, if v.default { " default" } else { "" }, v.params.len()),
        Stmt::Assign { target, op, value, .. } => {
            format!("({}= {} {})", op.map(|o| o.text()).unwrap_or(""), expr(target), expr(value))
        }
        Stmt::For { par, pat: p, iter, body, .. } => {
            format!("({} {} {} {})", if *par { "par-for" } else { "for" }, pat(p), expr(iter), expr(body))
        }
        Stmt::While { cond, body, .. } => format!("(while {} {})", expr(cond), expr(body)),
        Stmt::Return { value, guard, .. } => jump("return", value.as_ref(), guard.as_ref()),
        Stmt::Continue { guard, .. } => jump("continue", None, guard.as_ref()),
        Stmt::Break { guard, .. } => jump("break", None, guard.as_ref()),
        Stmt::Fail { value, guard, .. } => jump("fail", Some(value), guard.as_ref()),
        Stmt::Expr(e) => expr(e),
    }
}

fn jump(word: &str, value: Option<&Expr>, guard: Option<&Expr>) -> String {
    let mut s = format!("({word}");

    if let Some(v) = value {
        s.push(' ');
        s.push_str(&expr(v));
    }

    if let Some(g) = guard {
        s.push_str(" if ");
        s.push_str(&expr(g));
    }

    s.push(')');
    s
}

pub fn expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Unit => "()".into(),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Int(n, ty) => format!("{n}{}", ty.unwrap_or_default()),
        ExprKind::Float(f, _, ty) => format!("{f:?}{}", ty.unwrap_or_default()),
        ExprKind::Char(c) => format!("{c:?}"),
        ExprKind::Str(parts) => strparts(parts),
        ExprKind::Tagged { tag, parts } => format!("{tag}{}", strparts(parts)),
        ExprKind::Bytes(b) => format!("b{:?}", String::from_utf8_lossy(b)),
        ExprKind::Name(n) => name(n),
        ExprKind::Variant(n) => format!(".{n}"),
        ExprKind::Field(a, n) => format!("(. {} {n})", expr(a)),
        ExprKind::Call(f, args) => {
            let mut s = format!("(call {}", expr(f));

            for a in args {
                s.push(' ');

                if let Some(l) = &a.label {
                    s.push_str(&format!("~{l}:"));
                }

                s.push_str(&expr(&a.value));
            }

            s.push(')');
            s
        }
        ExprKind::Binary(op, a, b) => format!("({} {} {})", op.text(), expr(a), expr(b)),
        ExprKind::Unary(op, a) => format!(
            "({} {})",
            match op {
                UnOp::Neg => "neg",
                UnOp::Not => "!",
                UnOp::Deref => "*",
            },
            expr(a)
        ),
        ExprKind::Ref { mutable, expr: a } => format!("({} {})", if *mutable { "&mut" } else { "&" }, expr(a)),
        ExprKind::Unsafe(a) => format!("(unsafe {})", expr(a)),
        ExprKind::Dyn(a) => format!("(dyn {})", expr(a)),
        ExprKind::Move(a) => format!("(move {})", expr(a)),
        ExprKind::Index(a, b) => format!("(index {} {})", expr(a), expr(b)),
        ExprKind::Tuple(items) => format!("(tuple {})", items.iter().map(expr).collect::<Vec<_>>().join(" ")),
        ExprKind::Array(items) => format!("[{}]", items.iter().map(expr).collect::<Vec<_>>().join(" ")),
        ExprKind::Struct { name, fields } => format!(
            "({} {{{}}})",
            name.join("."),
            fields.iter().map(|(n, v)| format!("{n}: {}", expr(v))).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::RecordUpdate { base, fields } => format!(
            "({} with {})",
            expr(base),
            fields.iter().map(|(n, v)| format!("{n}: {}", expr(v))).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Closure { params, unit, body, .. } => {
            if let Some(op) = as_operator(e) {
                return format!("({})", op.text());
            }

            let mut ps: Vec<String> = params.iter().map(pat).collect();

            if *unit {
                ps.insert(0, "()".into());
            }

            format!("(fun [{}] {})", ps.join(" "), expr(body))
        }
        ExprKind::Function(arms_) => format!("(function {})", arms(arms_)),
        ExprKind::If { cond, then, else_ } => match else_ {
            Some(e) => format!("(if {} {} {})", expr(cond), expr(then), expr(e)),
            None => format!("(if {} {})", expr(cond), expr(then)),
        },
        ExprKind::IfLet { pat: p, value, then, else_ } => match else_ {
            Some(e) => format!("(if-let {} {} {} {})", pat(p), expr(value), expr(then), expr(e)),
            None => format!("(if-let {} {} {})", pat(p), expr(value), expr(then)),
        },
        ExprKind::Match { scrutinee, arms: a } => format!("(match {} {})", expr(scrutinee), arms(a)),
        ExprKind::Block(stmts) => format!("{{{}}}", stmts.iter().map(stmt).collect::<Vec<_>>().join("; ")),
        ExprKind::Try { expr: a, label } => match label {
            None => format!("(? {})", expr(a)),
            Some(TryLabel::Context(c) | TryLabel::Error(c)) => format!("(? {} {})", expr(a), expr(c)),
            Some(TryLabel::Variant { name, payload }) => match payload {
                Some(p) => format!("(? {} .{name} {})", expr(a), expr(p)),
                None => format!("(? {} .{name})", expr(a)),
            },
        },
        ExprKind::Await(a) => format!("(await {})", expr(a)),
        ExprKind::End => "end".into(),
        ExprKind::Range { start, end, inclusive } => {
            format!("({} {} {})", if *inclusive { "..=" } else { ".." }, expr(start), expr(end))
        }
        ExprKind::Todo => "???".into(),
        ExprKind::Exit(code) => format!("(exit {})", expr(code)),
    }
}

/// A name that the parser made up starts with a space.
fn name(n: &str) -> String {
    n.replace(' ', "_")
}

fn strparts(parts: &[StrPart]) -> String {
    let mut s = String::from("\"");

    for p in parts {
        match p {
            StrPart::Text(t) => s.push_str(&t.escape_debug().to_string()),
            StrPart::Hole { expr: e, spec } => {
                s.push_str("#{");
                s.push_str(&expr(e));

                if let Some(sp) = spec {
                    s.push(':');
                    s.push_str(sp);
                }

                s.push('}');
            }
        }
    }

    s.push('"');
    s
}

fn arms(arms: &[Arm]) -> String {
    arms.iter()
        .map(|a| match &a.guard {
            Some(g) => format!("[{} when {} -> {}]", pat(&a.pat), expr(g), expr(&a.body)),
            None => format!("[{} -> {}]", pat(&a.pat), expr(&a.body)),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn pat(p: &Pat) -> String {
    match &p.kind {
        PatKind::Wild => "_".into(),
        PatKind::Bind { name, mutable } => {
            let name = self::name(name);

            if *mutable {
                format!("mut {name}")
            } else {
                name
            }
        }
        PatKind::Lit(e) => expr(e),
        PatKind::Range { start, end, inclusive } => {
            format!("({} {} {})", if *inclusive { "..=" } else { ".." }, expr(start), expr(end))
        }
        PatKind::Tuple(items) => format!("(tuple {})", items.iter().map(pat).collect::<Vec<_>>().join(" ")),
        PatKind::Variant { name, args, record, .. } => {
            let mut s = format!("(.{name}");

            for a in args {
                s.push(' ');
                s.push_str(&pat(a));
            }

            if let Some((fields, rest)) = record {
                s.push_str(" {");
                s.push_str(&fields.iter().map(|(n, p)| format!("{n}: {}", pat(p))).collect::<Vec<_>>().join(", "));

                if *rest {
                    s.push_str(", ..");
                }

                s.push('}');
            }

            s.push(')');
            s
        }
        PatKind::Struct { name, fields, rest } => format!(
            "({name}{{{}{}}})",
            fields.iter().map(|(n, p)| format!("{n}: {}", pat(p))).collect::<Vec<_>>().join(", "),
            if *rest { ", .." } else { "" }
        ),
        PatKind::Slice { before, rest, after } => {
            let mut items: Vec<String> = before.iter().map(pat).collect();

            if let Some(r) = rest {
                items.push(format!("..{}", r.name.as_deref().unwrap_or_default()));
            }

            items.extend(after.iter().map(pat));
            format!("[{}]", items.join(" "))
        }
        PatKind::Or(alts) => format!("(| {})", alts.iter().map(pat).collect::<Vec<_>>().join(" ")),
        PatKind::As(p, n) => format!("(as {} {n})", pat(p)),
        PatKind::Unit => "()".into(),
    }
}

/// `&(T?)` is a borrow of an Option, and `&T?` an Option of a borrow.
pub(crate) fn behind_borrow(inner: String) -> String {
    if inner.ends_with('?') || inner.starts_with("async ") {
        format!("({inner})")
    } else {
        inner
    }
}

/// A `&` or `&mut` of the type `inner`. `& &mut u32` can be read again, and `&&mut u32` can't.
pub(crate) fn borrow_of(mutable: bool, inner: String) -> String {
    match behind_borrow(inner) {
        inner if mutable => format!("&mut {inner}"),
        inner if inner.starts_with('&') => format!("& {inner}"),
        inner => format!("&{inner}"),
    }
}

/// A type as the program would write it.
pub fn ty(t: &Type) -> String {
    let all = |ts: &[Type]| ts.iter().map(ty).collect::<Vec<_>>();

    match t {
        Type::Path { segments, args } if args.is_empty() => segments.join("."),
        Type::Path { args, .. } if t.is_async() => format!("async {}", ty(&args[0])),
        Type::Path { segments, args } => format!("{}<{}>", segments.join("."), all(args).join(", ")),
        Type::Ref { mutable, inner } => borrow_of(*mutable, ty(inner)),
        Type::Ptr { mutable, inner } => {
            format!("*{} {}", if *mutable { "mut" } else { "const" }, behind_borrow(ty(inner)))
        }
        Type::Tuple(ts) => format!("({})", all(ts).join(", ")),
        Type::Dyn(name) => format!("dyn {name}"),
        Type::Array { elem, len: Some(len) } => format!("[{}; {}]", ty(elem), expr(len)),
        Type::Array { elem, .. } | Type::Slice(elem) => format!("[{}]", ty(elem)),
        Type::Option(t) if t.is_async() => format!("({})?", ty(t)),
        Type::Option(t) => format!("{}?", ty(t)),
        Type::Fn { params, ret } => format!("({} -> {})", all(params).join(" -> "), ty(ret)),
        Type::Infer => "_".into(),
    }
}
