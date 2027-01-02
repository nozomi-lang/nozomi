// Made by `nozomi build --crate ../../pricing/pricing.nz`. Changes here are lost.
// What Nozomi adds here may be used, changed and passed on under any terms.
#![cfg_attr(rustfmt, rustfmt::skip)]
#![allow(warnings, clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction, clippy::cargo)]

#[cfg(not(target_pointer_width = "64"))]
compile_error!("this crate is from Nozomi, where a `usize` has 64 bits, so it can't run on a computer with 32 bits");

// What this needs of Nozomi's library and runtime.
include!("runtime.rs");

pub mod from_rust {
    use super::*;

    #[inline]
    pub fn bills(orders: &[::orders::Order]) -> ::std::vec::Vec<crate::Bill> {
        let result = super::bills_01(nz::List(orders));
        let result = result.into_iter().map(|x| to_rust_Bill_1(x)).collect::<::std::vec::Vec<_>>();
        result
    }

    #[inline]
    pub fn euros(cents: u64) -> ::std::string::String {
        let result = super::euros_01(cents);
        let result = nz::rust_text(result);
        result
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shipping_1 {
    V_Free,
    V_Paid(u64),
}
impl nz::Show for Shipping_1 {
    fn debug(&self, out: &mut String) {
        match self {
        Shipping_1::V_Free => {
        out.push_str("Free");
        }
        Shipping_1::V_Paid(p0) => {
        out.push_str("Paid");
        out.push_str(" { ");
        out.push_str("cents: ");
        p0.debug(out);
        out.push_str(" }");
        }
        }
    }
    fn compound(&self) -> bool { false }
}

fn to_rust_Shipping_1(x: Shipping_1) -> crate::Shipping { match x { Shipping_1::V_Free => crate::Shipping::Free, Shipping_1::V_Paid(p0) => crate::Shipping::Paid { cents: p0 }, } }
fn from_rust_Shipping_1(x: crate::Shipping) -> Shipping_1 { match x { crate::Shipping::Free => Shipping_1::V_Free, crate::Shipping::Paid { cents: p0 } => Shipping_1::V_Paid(p0), } }

#[derive(Clone, PartialEq, Eq)]
struct Bill_1 {
    f_customer: String,
    f_cents: u64,
    f_shipping: Shipping_1,
}
impl nz::Show for Bill_1 {
    fn debug(&self, out: &mut String) {
        out.push_str("Bill { ");
        out.push_str("customer: ");
        self.f_customer.debug(out);
        out.push_str(", cents: ");
        self.f_cents.debug(out);
        out.push_str(", shipping: ");
        self.f_shipping.debug(out);
        out.push_str(" }");
    }
}

fn to_rust_Bill_1(x: Bill_1) -> crate::Bill { crate::Bill { customer: nz::rust_text(x.f_customer), cents: x.f_cents, shipping: to_rust_Shipping_1(x.f_shipping), } }
fn from_rust_Bill_1(x: crate::Bill) -> Bill_1 { Bill_1 { f_customer: nz::text_from(x.customer), f_cents: x.cents, f_shipping: from_rust_Shipping_1(x.shipping), } }

fn bill_02(mut customer_1: String, mut cents_2: u64, ) -> Bill_1 {
{
let mut shipping_4: Shipping_1 = (if (*(&cents_2) < *(&5000_u64)) { {
let mut field_3_: u64 = 495_u64;
Shipping_1::V_Paid(field_3_, )
} } else { Shipping_1::V_Free });
let mut extra_7: u64 = 'm1: { let mut on2 = shipping_4;
match (&on2) {
Shipping_1::V_Free => {
break 'm1 0_u64;
}
Shipping_1::V_Paid(_) => {
let Shipping_1::V_Paid(b3) = on2 else { unreachable!() };
let mut cents_6 = b3;
break 'm1 cents_6;
}
_ => unreachable!()
} };
Bill_1 { f_customer: customer_1, f_cents: nz::Num::add(cents_2, extra_7, "pricing.nz:21:27"), f_shipping: shipping_4, }
}
}

fn bills_01(mut orders_1: nz::List<'_, ::orders::Order>, ) -> Vector<Bill_1> {
{
let mut sums_2: Nozomi_Core_Map_399575 = new_0642238();
'loop2: for item1 in (nz::List(&*orders_1.0)).0.iter() {
let mut order_3 = item1;
{
(if (*(&((*order_3).status)) == *(&(<::orders::Status>::Open))) { {
let by4 = ((*order_3).cents);
match &mut (*{ let mut lent9: String;
let a6 = (nz::Str(&((&((*order_3).customer)))[..])); let a7 = nz::default::<u64>(); let a8 = false; entry_0697281((&mut sums_2), a6, a7, a8, ) }) { place5 => *place5 = nz::Num::add(*place5, by4, "pricing.nz:7:35") };

} })
};
}
let mut bills_10: Vector<Bill_1> = nz::items_collect(nz::steps_map((sums_2).into_iter(), (|mut arg_7_: (String, u64,), | -> Bill_1 { {
let mut let10 = arg_7_;
let (b11, b12,) = let10;
let mut customer_8 = b11;
let mut cents_9 = b12;
bill_02(customer_8, cents_9, )
} }), ), );
nz::vector_sort_by((&mut bills_10), (|mut arg_12_: &Bill_1, | -> u64 { {
let mut bill_13: &Bill_1 = arg_12_;
((*bill_13).f_cents)
} }), true);
vector_reverse((&mut bills_10), );
bills_10
}
}

fn euros_01(mut cents_1: u64, ) -> String {
{ let mut nz_text; nz_text = string_with_capacity(30); nz_text.push_str("€"); nz::Show::display((&nz::Num::div(cents_1, 100_u64, "pricing.nz:23:25")), &mut nz_text); nz_text.push_str("."); nz::pad(nz_text.len(), { nz::Show::display((&nz::Num::rem(cents_1, 100_u64, "pricing.nz:23:40")), &mut nz_text); &mut nz_text }, '0', 2); nz_text }
}

