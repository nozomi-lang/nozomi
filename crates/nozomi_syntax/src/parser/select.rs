//! `select`, which waits for the first of several events and runs its arm.
//! It becomes this, where only the compiler can write `select_2`:
//!
//! ```text
//! let (a, b) = await select_2 jobs.recv (Time.sleep time)
//! match move a with
//!   | Some a -> match move a with …the arms with `<- jobs.recv`
//!   | None -> match b.unwrap with …the arms with `<- Time.sleep time`
//! ```

use super::*;

/// The most events that the runtime can wait for at once.
const MOST: usize = 8;

/// Where the functions are that wait. A program can't write this name.
pub const SELECT: &str = " select";

/// What the names for the results of the events start with.
pub const EVENT: &str = " event";

/// The arms of one event, in which each kind of result has its arm.
struct Event<'s> {
    waits_for: Expr,
    words: Vec<(bool, &'s str)>,
    arms: Vec<Arm>,
}

impl<'s> Parser<'s> {
    /// After `select`.
    pub(super) fn select(&mut self, start: usize) -> PResult<Expr> {
        let mut events: Vec<Event> = Vec::new();

        for (arm, waits_for) in self.node(NodeKind::Block, |p| p.arms_of(true))? {
            let Some(waits_for) = waits_for else {
                let help = "write `| job <- jobs.recv -> …`";
                self.mistake(arm.pat.span.clone(), "an arm of a `select` says what it waits for", help, vec![]);
                continue;
            };
            let words = self.words_in(&waits_for.span);

            match events.iter_mut().find(|e| e.words == words) {
                Some(event) => event.arms.push(arm),
                None => events.push(Event { waits_for, words, arms: vec![arm] }),
            }
        }

        let span = self.span_from(start);

        if events.len() > MOST {
            self.error(span.clone(), format!("a `select` can wait for at most {MOST} things"));
            events.truncate(MOST);
        }

        Ok(waits_for_one(events, &span))
    }

    /// The tokens in `span`, and which ones touch the one before: `f -x` isn't
    /// `f - x`.
    fn words_in(&self, span: &Span) -> Vec<(bool, &'s str)> {
        let tokens = self.toks.iter().filter(|t| span.start <= t.span.start && t.span.start < span.end);
        let tokens = tokens.filter(|t| !is_layout(t.kind));
        tokens.map(|t| (t.touches && t.span.start > span.start, self.text_of(t))).collect()
    }
}

fn waits_for_one(events: Vec<Event>, span: &Span) -> Expr {
    let e = |kind| Expr { kind, span: span.clone() };
    let name = |i: usize| format!("{EVENT}{i}");
    let the = |i| Box::new(e(ExprKind::Name(name(i))));
    let taken = |i| Box::new(e(ExprKind::Move(the(i))));
    let bind = |i| Pat { kind: PatKind::Bind { name: name(i), mutable: false }, span: span.clone() };
    let variant = |name: &str, args| Pat {
        kind: PatKind::Variant { path: Vec::new(), name: name.into(), args, record: None },
        span: span.clone(),
    };
    let count = events.len();
    let (mut waits, arms): (Vec<Expr>, Vec<Vec<Arm>>) = events.into_iter().map(|e| (e.waits_for, e.arms)).unzip();
    let spans: Vec<Span> = waits.iter().map(|event| event.span.clone()).collect();
    // The span says which event it is when its arms don't cover everything.
    let happened = |i: usize, scrutinee, arms| Expr {
        kind: ExprKind::Match { scrutinee: Box::new(Expr { kind: scrutinee, span: spans[i].clone() }), arms },
        span: spans[i].clone(),
    };

    let (pat, value) = match count {
        0 => return e(ExprKind::Unit),
        1 => (bind(0), waits.remove(0)),
        _ => {
            let function = e(ExprKind::Field(Box::new(e(ExprKind::Name(SELECT.into()))), format!("select_{count}")));
            let waits = waits.into_iter().map(|value| Arg { label: None, value }).collect();
            let all = PatKind::Tuple((0..count).map(bind).collect());
            (Pat { kind: all, span: span.clone() }, e(ExprKind::Call(Box::new(function), waits)))
        }
    };

    let value = e(ExprKind::Await(Box::new(value)));
    let mut whole = e(ExprKind::Unit);

    for (i, arms) in arms.into_iter().enumerate().rev() {
        if i + 1 == count {
            let result = if count == 1 { ExprKind::Move(the(i)) } else { ExprKind::Field(the(i), "unwrap".into()) };
            whole = happened(i, result, arms);
            continue;
        }

        let arms = vec![
            Arm { pat: variant("Some", vec![bind(i)]), guard: None, body: happened(i, ExprKind::Move(the(i)), arms) },
            Arm { pat: variant("None", vec![]), guard: None, body: whole },
        ];
        whole = e(ExprKind::Match { scrutinee: taken(i), arms });
    }

    let wait = Stmt::Let { pat, ty: None, value, else_: None, span: span.clone() };
    e(ExprKind::Block(vec![wait, Stmt::Expr(whole)]))
}
