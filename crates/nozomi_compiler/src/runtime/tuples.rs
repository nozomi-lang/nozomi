
// ---- Tuples whose parts are dropped from last to first

/// Rust drops the fields of a struct as they are declared, so these declare
/// the last one first.
macro_rules! last_first { ($($name:ident: $($t:ident $p:ident)*, $($last:ident $q:ident)*;)*) => { $(
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct $name<$($t),*> { $(pub $q: $last),* }

    impl<$($t),*> From<($($t,)*)> for $name<$($t),*> {
        fn from(($($p,)*): ($($t,)*)) -> Self { $name { $($p),* } }
    }
    impl<$($t: PartialOrd),*> PartialOrd for $name<$($t),*> {
        fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { ($(&self.$p,)*).partial_cmp(&($(&o.$p,)*)) }
    }
    impl<$($t: Ord),*> Ord for $name<$($t),*> {
        fn cmp(&self, o: &Self) -> std::cmp::Ordering { ($(&self.$p,)*).cmp(&($(&o.$p,)*)) }
    }
    impl<$($t: Show),*> Show for $name<$($t),*> {
        fn debug(&self, out: &mut String) {
            out.push('(');
            let mut between = "";
            $( out.push_str(std::mem::replace(&mut between, ", ")); self.$p.debug(out); )*
            out.push(')')
        }
    }
)* } }
last_first! {
    Tuple2: A p0 B p1, B p1 A p0;
    Tuple3: A p0 B p1 C p2, C p2 B p1 A p0;
    Tuple4: A p0 B p1 C p2 D p3, D p3 C p2 B p1 A p0;
    Tuple5: A p0 B p1 C p2 D p3 E p4, E p4 D p3 C p2 B p1 A p0;
    Tuple6: A p0 B p1 C p2 D p3 E p4 F p5, F p5 E p4 D p3 C p2 B p1 A p0;
    Tuple7: A p0 B p1 C p2 D p3 E p4 F p5 G p6, G p6 F p5 E p4 D p3 C p2 B p1 A p0;
    Tuple8: A p0 B p1 C p2 D p3 E p4 F p5 G p6 H p7, H p7 G p6 F p5 E p4 D p3 C p2 B p1 A p0;
    Tuple9: A p0 B p1 C p2 D p3 E p4 F p5 G p6 H p7 I p8, I p8 H p7 G p6 F p5 E p4 D p3 C p2 B p1 A p0;
    Tuple10: A p0 B p1 C p2 D p3 E p4 F p5 G p6 H p7 I p8 J p9, J p9 I p8 H p7 G p6 F p5 E p4 D p3 C p2 B p1 A p0;
    Tuple11: A p0 B p1 C p2 D p3 E p4 F p5 G p6 H p7 I p8 J p9 K p10, K p10 J p9 I p8 H p7 G p6 F p5 E p4 D p3 C p2 B p1 A p0;
    Tuple12: A p0 B p1 C p2 D p3 E p4 F p5 G p6 H p7 I p8 J p9 K p10 L p11, L p11 K p10 J p9 I p8 H p7 G p6 F p5 E p4 D p3 C p2 B p1 A p0;
}
impl<A, B> Pair for Tuple2<A, B> {
    type First = A;
    type Second = B;
    #[inline(always)]
    fn parts(self) -> (A, B) { (self.p0, self.p1) }
}
