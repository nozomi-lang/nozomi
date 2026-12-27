// Made by `nozomi build --crate pricing.nz`. Changes here are lost.
#![cfg_attr(rustfmt, rustfmt::skip)]
#![allow(warnings, clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction, clippy::cargo)]

#[cfg(not(target_pointer_width = "64"))]
compile_error!("this crate is from Nozomi, where a `usize` has 64 bits, so it can't run on a computer with 32 bits");

pub mod from_rust {
    use super::*;

    #[inline]
    pub fn bills(orders: &[::orders::Order]) -> ::std::vec::Vec<crate::Bill> {
        let mut orders = nz::lend_list(orders);
        let result = super::bills_1(&orders);
        let result = result.into_iter().map(|x| to_rust_Bill_1(x)).collect::<::std::vec::Vec<_>>();
        result
    }

    #[inline]
    pub fn euros(cents: u64) -> ::std::string::String {
        let result = super::euros_2(cents);
        let result = nz::rust_text(result);
        result
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shipping_0 {
    V_Free,
    V_Paid(u64),
}
impl nz::Show for Shipping_0 {
    fn debug(&self, out: &mut String) {
        match self {
        Shipping_0::V_Free => {
        out.push_str("Free");
        }
        Shipping_0::V_Paid(p0) => {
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

fn to_rust_Shipping_0(x: Shipping_0) -> crate::Shipping { match x { Shipping_0::V_Free => crate::Shipping::Free, Shipping_0::V_Paid(p0) => crate::Shipping::Paid { cents: p0 }, } }
fn from_rust_Shipping_0(x: crate::Shipping) -> Shipping_0 { match x { crate::Shipping::Free => Shipping_0::V_Free, crate::Shipping::Paid { cents: p0 } => Shipping_0::V_Paid(p0), } }

#[derive(Clone, PartialEq, Eq)]
struct Bill_1 {
    f_customer: String,
    f_cents: u64,
    f_shipping: Shipping_0,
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

fn to_rust_Bill_1(x: Bill_1) -> crate::Bill { crate::Bill { customer: nz::rust_text(x.f_customer), cents: x.f_cents, shipping: to_rust_Shipping_0(x.f_shipping), } }
fn from_rust_Bill_1(x: crate::Bill) -> Bill_1 { Bill_1 { f_customer: nz::text_from(x.customer), f_cents: x.cents, f_shipping: from_rust_Shipping_0(x.shipping), } }

impl Clone for String { fn clone(&self) -> Self { string_clone(self) } }
impl Drop for String { fn drop(&mut self) { string_drop(self) } }
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct String {
    f_utf8: Vector<u8>,
}

impl<T: Clone> Clone for Vector<T> { fn clone(&self) -> Self { vector_clone(self) } }
impl<T> Drop for Vector<T> { fn drop(&mut self) { vector_drop(self) } }
#[derive()]
struct Vector<T> {
    f_block: Block<T>,
    f_count: usize,
    items: std::marker::PhantomData<(T,)>,
}

impl<T: Clone> Clone for Block<T> { fn clone(&self) -> Self { nz::trap("a `Block` can't be copied: it has a destructor and no `impl Clone`", "") } }
impl<T> Drop for Block<T> { fn drop(&mut self) { drop_437(self) } }
#[derive()]
struct Block<T> {
    f_start: std::ptr::NonNull<T>,
    f_size: usize,
    items: std::marker::PhantomData<(T,)>,
}
impl<T: nz::Show> nz::Show for Block<T> {
    fn debug(&self, out: &mut String) {
        out.push_str("Block { ");
        out.push_str("start: ");
        self.f_start.as_ptr().debug(out);
        out.push_str(", size: ");
        self.f_size.debug(out);
        out.push_str(" }");
    }
}

impl<T: Clone> Clone for Items<T> { fn clone(&self) -> Self { items_clone(self) } }
impl<T> Drop for Items<T> { fn drop(&mut self) { items_drop(self) } }
#[derive()]
struct Items<T> {
    f_block: Block<T>,
    f_start: usize,
    f_end: usize,
    items: std::marker::PhantomData<(T,)>,
}

#[derive(Clone)]
struct Nozomi_Core_Map_6 {
    f_seed: u64,
    f_entries: Nozomi_Core_Entries_8,
    f_tags: Vector<u64>,
    f_places: Vector<u32>,
}
impl Nozomi_Core_Map_6 {
    fn iter(&self) -> impl Iterator<Item = (&String, &u64)> {
        let e = &self.f_entries;
        // SAFETY: these are the entries that are there, and `self` is borrowed as long.
        nz::places(e.f_end, e.f_gaps, &e.f_gone).map(|i| unsafe { &*e.f_block.f_start.add(i) }).map(|e| (&e.f_key, &e.f_value))
    }
    fn iter_mut(&mut self) -> impl Iterator<Item = (&String, &mut u64)> {
        let e = &self.f_entries;
        // SAFETY: as in `iter`, and each one is lent once.
        nz::places(e.f_end, e.f_gaps, &e.f_gone).map(|i| unsafe { &mut *e.f_block.f_start.cast_mut().add(i) }).map(|e| (&e.f_key, &mut e.f_value))
    }
    fn into_iter(self) -> impl Iterator<Item = (String, u64,)> {
        let e = std::mem::ManuallyDrop::new(self.f_entries);
        let gone = unsafe { std::ptr::read(&e.f_gone) };
        // SAFETY: nothing else uses or drops what `e` has.
        unsafe { nz::together(e.f_block.f_start.cast_mut(), e.f_block.f_size, e.f_end, e.f_gaps, gone) }.map(|e| (e.f_key, e.f_value,))
    }
}
impl Default for Nozomi_Core_Map_6 {
    fn default() -> Self {
        let f_block = Block_9 { f_start: std::ptr::dangling(), f_size: 0 };
        let f_entries = Nozomi_Core_Entries_8 { f_block, f_end: 0, f_gaps: 0, f_gone: nz::vector([]) };
        Nozomi_Core_Map_6 { f_seed: nz::entropy() as u64, f_entries: f_entries.into(), f_tags: nz::vector([]), f_places: nz::vector([]) }
    }
}
impl nz::Show for Nozomi_Core_Map_6 {
    fn debug(&self, out: &mut String) { nz::show_map(self.iter(), out) }
}

#[derive(Clone)]
struct Nozomi_Core_Map_Entry_7 {
    f_key: String,
    f_value: u64,
}
impl nz::Show for Nozomi_Core_Map_Entry_7 {
    fn debug(&self, out: &mut String) {
        out.push_str("Entry { ");
        out.push_str("key: ");
        self.f_key.debug(out);
        out.push_str(", value: ");
        self.f_value.debug(out);
        out.push_str(" }");
    }
}

impl Clone for Nozomi_Core_Entries_8 { fn clone(&self) -> Self { clone_439(self) } }
impl Drop for Nozomi_Core_Entries_8 { fn drop(&mut self) { drop_438(self) } }
#[derive()]
struct Nozomi_Core_Entries_8 {
    f_block: Block_9,
    f_end: usize,
    f_gaps: usize,
    f_gone: Vector<u64>,
}
impl nz::Show for Nozomi_Core_Entries_8 {
    fn debug(&self, out: &mut String) {
        out.push_str("Entries { ");
        out.push_str("block: ");
        self.f_block.debug(out);
        out.push_str(", end: ");
        self.f_end.debug(out);
        out.push_str(", gaps: ");
        self.f_gaps.debug(out);
        out.push_str(", gone: ");
        self.f_gone.debug(out);
        out.push_str(" }");
    }
}

unsafe impl Send for Block_9 {}
unsafe impl Sync for Block_9 {}
impl Clone for Block_9 { fn clone(&self) -> Self { nz::trap("a `Block` can't be copied: it has a destructor and no `impl Clone`", "") } }
impl Drop for Block_9 { fn drop(&mut self) { drop_440(self) } }
#[derive()]
struct Block_9 {
    f_start: *const Nozomi_Core_Map_Entry_7,
    f_size: usize,
}
impl nz::Show for Block_9 {
    fn debug(&self, out: &mut String) {
        out.push_str("Block { ");
        out.push_str("start: ");
        self.f_start.cast_mut().debug(out);
        out.push_str(", size: ");
        self.f_size.debug(out);
        out.push_str(" }");
    }
}

impl nz::Show for ::orders::Order {
    fn debug(&self, out: &mut String) { use nz::{RustDisplay, RustDebug, RustName}; (&nz::Rusty(self)).debugged("Order", out) }
}

impl nz::Show for ::orders::Status {
    fn debug(&self, out: &mut String) { use nz::{RustDisplay, RustDebug, RustName}; (&nz::Rusty(self)).debugged("Status", out) }
}

fn drop_437<T>(mut self_450: &'_ mut Block<T>, ) -> () {
{
nz::free(((*self_450).f_start.as_ptr()), ((*self_450).f_size), )
}
}

fn drop_at_447(mut self_448: &'_ mut Block_9, mut i_449: usize, ) -> () {
{
nz::debug_check((*(&i_449) < *(&((*self_448).f_size))), "std/block.nz:22:5");
nz::ptr_drop_in_place(nz::ptr_add(((*self_448).f_start.cast_mut()), i_449, ), )
}
}

fn drop_438(mut self_445: &'_ mut Nozomi_Core_Entries_8, ) -> () {
{
'loop_2: for item_1 in 0_usize..((*self_445).f_end) {
let mut i_446 = item_1;
{
(if (!is_gap_392((&(*self_445)), i_446, )) { {
drop_at_447((&mut ((*self_445).f_block)), i_446, )
} })
};
}

}
}

fn clone_439(mut self_442: &'_ Nozomi_Core_Entries_8, ) -> Nozomi_Core_Entries_8 {
{
let mut block_443: Block_9 = new_435(len_384((&((*self_442).f_block)), ), );
'loop_4: for item_3 in 0_usize..((*self_442).f_end) {
let mut i_444 = item_3;
{
(if (!is_gap_392(self_442, i_444, )) { {
{ let a5 = i_444; let a6 = nz::clone((&(*at_378((&((*self_442).f_block)), i_444, ))), ); write_347((&mut block_443), a5, a6, ) }
} })
};
}
Nozomi_Core_Entries_8 { f_block: block_443, f_end: ((*self_442).f_end), f_gaps: ((*self_442).f_gaps), f_gone: nz::clone((&((*self_442).f_gone)), ), }
}
}

fn drop_440(mut self_441: &'_ mut Block_9, ) -> () {
{
nz::free(((*self_441).f_start.cast_mut()), ((*self_441).f_size), )
}
}

fn new_435(mut size_436: usize, ) -> Block_9 {
Block_9 { f_start: nz::alloc::<Nozomi_Core_Map_Entry_7>(size_436, ), f_size: size_436, }
}

fn new_434() -> Nozomi_Core_Entries_8 {
Nozomi_Core_Entries_8 { f_block: new_435(0_usize, ), f_end: 0_usize, f_gaps: 0_usize, f_gone: nz::vector::<u64, 0>([]), }
}

fn new_289() -> Nozomi_Core_Map_6 {
Nozomi_Core_Map_6 { f_seed: nz::int_from::<u64>(nz::entropy(), "std/core/map.nz:32:29"), f_entries: new_434().into(), f_tags: nz::vector::<u64, 0>([]), f_places: nz::vector::<u32, 0>([]), }
}

fn hash_319(mut self_432: &'_ Nozomi_Core_Map_6, mut key_433: &'_ String, ) -> u64 {
(if has_table_342(self_432, ) { nz::hash((&(*key_433)), ((*self_432).f_seed), ) } else { 0_u64 })
}

fn Nozomi_Core_Eight_equal_421(mut bytes_429: u64, mut byte_430: u64, ) -> u64 {
{
let mut difference_431: u64 = (bytes_429 ^ nz::Num::mul(byte_430, 72340172838076673_u64, "std/core/eight.nz:9:28"));
((nz::Num::sub(nz::Fits::mul(72340172838076673_u64, 128_u64, "std/core/eight.nz:5:25"), (difference_431 & (!nz::Fits::mul(72340172838076673_u64, 128_u64, "std/core/eight.nz:5:25"))), "std/core/eight.nz:11:3") & (!difference_431)) & nz::Fits::mul(72340172838076673_u64, 128_u64, "std/core/eight.nz:5:25"))
}
}

fn entry_of_424<'p0: 'r, 'in0: 'r, 'r>(mut self_427: &'p0 Nozomi_Core_Map_6, mut slot_428: usize, ) -> &'r Nozomi_Core_Map_Entry_7 {
at_374((&((*self_427).f_entries)), nz::int_from::<usize>((*nz::at(&((*self_427).f_places), slot_428, "std/core/map.nz:42:100")), "std/core/map.nz:42:76"), )
}

fn Nozomi_Core_Eight_without_first_425(mut answer_426: u64, ) -> u64 {
(answer_426 & nz::Num::sub(answer_426, 1_u64, "std/core/eight.nz:21:45"))
}

fn find_406(mut self_413: &'_ Nozomi_Core_Map_6, mut key_414: &'_ String, mut hash_415: u64, ) -> Option<usize> {
{
(if vector_is_empty((&((*self_413).f_tags)), ) { return <Option<usize>>::None });
let mut tag_416: u64 = Nozomi_Core_Map_tag_of_360(hash_415, );
let mut last_417: usize = nz::Num::sub(vector_len((&((*self_413).f_tags)), ), 1_usize, "std/core/map.nz:61:16");
let mut group_418: usize = (nz::int_from::<usize>(hash_415, "std/core/map.nz:62:21") & last_417);
let mut step_419: usize = 0_usize;
'loop_7: loop {
{
let mut tags_420: u64 = (*nz::inside(&((*self_413).f_tags), group_418, "std/core/map.nz:68:28"));
let mut same_422: u64 = Nozomi_Core_Eight_equal_421(tags_420, tag_416, );
'loop_8: while (*(&same_422) != *(&0_u64)) {
{
let mut slot_423: usize = nz::Int::wrap_add(nz::Int::wrap_mul(group_418, 8_usize, "std/core/map.nz:72:20"), Nozomi_Core_Eight_first_224(same_422, ), "std/core/map.nz:72:20");
(if (*(&((*entry_of_424(self_413, slot_423, )).f_key)) == *(&(*key_414))) { return <Option<usize>>::Some(slot_423, ) });
let new_9 = Nozomi_Core_Eight_without_first_425(same_422, );
same_422 = new_9;

};
}
(if (*(&Nozomi_Core_Eight_ascii_357(tags_420, )) != *(&0_u64)) { break 'loop_7 });
let new_10 = nz::Int::wrap_add(step_419, 1_usize, "std/core/map.nz:77:14");
step_419 = new_10;
let new_11 = (nz::Int::wrap_add(group_418, step_419, "std/core/map.nz:78:15") & last_417);
group_418 = new_11;

};
}
<Option<usize>>::None
}
}

fn find_in_few_409(mut self_410: &'_ Nozomi_Core_Map_6, mut key_411: &'_ String, ) -> Option<usize> {
{
'loop_13: for item_12 in 0_usize..(((*self_410).f_entries).f_end) {
let mut place_412 = item_12;
{
(if (*(&((*at_374((&((*self_410).f_entries)), place_412, )).f_key)) == *(&(*key_411))) { return <Option<usize>>::Some(place_412, ) });

};
}
<Option<usize>>::None
}
}

fn place_of_321(mut self_403: &'_ Nozomi_Core_Map_6, mut key_404: &'_ String, mut hash_405: u64, ) -> Option<usize> {
{
(if has_table_342(self_403, ) { <Option<usize>>::Some(nz::int_from::<usize>((*nz::at(&((*self_403).f_places), 'm14: { let mut on_15 = find_406(self_403, (&(*key_404)), hash_405, );
match (&on_15) {
Some(_) => {
let Some(b16) = on_15 else { unreachable!() };
let mut value_407_ = b16;
break 'm14 value_407_;
}
None => {
break 'm14 return <Option<usize>>::None;
}
_ => unreachable!()
} }, "std/core/map.nz:48:57")), "std/core/map.nz:48:33"), ) } else { find_in_few_409(self_403, (&(*key_404)), ) })
}
}

fn is_full_339(mut self_402: &'_ Nozomi_Core_Entries_8, ) -> bool {
(*(&((*self_402).f_end)) == *(&len_384((&((*self_402).f_block)), )))
}

fn Nozomi_Core_Entries_bit_400(mut i_401: usize, ) -> u64 {
nz::Int::shl(1_u64, nz::int_from::<u64>(nz::Num::rem(i_401, 64_usize, "std/core/entries.nz:13:42"), "std/core/entries.nz:13:33"), "std/core/entries.nz:13:28")
}

fn is_gap_392(mut self_398: &'_ Nozomi_Core_Entries_8, mut i_399: usize, ) -> bool {
{
(((*(&((*self_398).f_gaps)) > *(&0_usize)) && (*(&nz::Num::div(i_399, 64_usize, "std/core/entries.nz:22:22")) < *(&vector_len((&((*self_398).f_gone)), )))) && (*(&((*nz::at(&((*self_398).f_gone), nz::Num::div(i_399, 64_usize, "std/core/entries.nz:22:59"), "std/core/entries.nz:22:59")) & Nozomi_Core_Entries_bit_400(i_399, ))) != *(&0_u64)))
}
}

fn shift_393(mut self_394: &'_ mut Block_9, mut source_395: usize, mut target_396: usize, mut count_397: usize, ) -> () {
{
nz::debug_check(((*(&nz::Num::add(source_395, count_397, "std/block.nz:42:29")) <= *(&((*self_394).f_size))) && (*(&nz::Num::add(target_396, count_397, "std/block.nz:42:60")) <= *(&((*self_394).f_size)))), "std/block.nz:42:5");
nz::ptr_copy_from(nz::ptr_add(((*self_394).f_start.cast_mut()), target_396, ), nz::ptr_add(((*self_394).f_start.cast_mut()), source_395, ), count_397, )
}
}

fn close_gaps_383(mut self_389: &'_ mut Nozomi_Core_Entries_8, ) -> () {
{
let mut end_390: usize = 0_usize;
'loop_18: for item_17 in 0_usize..((*self_389).f_end) {
let mut i_391 = item_17;
{
(if (!is_gap_392((&(*self_389)), i_391, )) { {
shift_393((&mut ((*self_389).f_block)), i_391, end_390, 1_usize, );
let by_19 = 1_usize;
match &mut end_390 { place_20 => *place_20 = nz::Num::add(*place_20, by_19, "std/core/entries.nz:67:9") };

} })
};
}
let new_21 = end_390;
((*self_389).f_end) = new_21;
let new_22 = 0_usize;
((*self_389).f_gaps) = new_22;
let new_23 = nz::vector::<u64, 0>([]);
((*self_389).f_gone) = new_23;

}
}

fn len_384(mut self_388: &'_ Block_9, ) -> usize {
((*self_388).f_size)
}

fn resize_385(mut self_386: &'_ mut Block_9, mut size_387: usize, ) -> () {
{
let new_24 = nz::resize(((*self_386).f_start.cast_mut()), ((*self_386).f_size), size_387, );
((*self_386).f_start) = new_24;
let new_25 = size_387;
((*self_386).f_size) = new_25;

}
}

fn resize_370(mut self_381: &'_ mut Nozomi_Core_Entries_8, mut size_382: usize, ) -> () {
{
(if (*(&((*self_381).f_gaps)) > *(&0_usize)) { close_gaps_383((&mut (*self_381)), ) });
(if (*(&size_382) != *(&len_384((&((*self_381).f_block)), ))) { resize_385((&mut ((*self_381).f_block)), size_382, ) })
}
}

fn at_378<'p0: 'r, 'in0: 'r, 'r>(mut self_379: &'p0 Block_9, mut i_380: usize, ) -> &'r Nozomi_Core_Map_Entry_7 {
{
nz::debug_check((*(&i_380) < *(&((*self_379).f_size))), "std/block.nz:27:5");
(&(*nz::ptr_place_mut(nz::ptr_add(((*self_379).f_start.cast_mut()), i_380, ), )))
}
}

fn at_374<'p0: 'r, 'in0: 'r, 'r>(mut self_376: &'p0 Nozomi_Core_Entries_8, mut i_377: usize, ) -> &'r Nozomi_Core_Map_Entry_7 {
at_378((&((*self_376).f_block)), i_377, )
}

fn make_room_340(mut self_369: &'_ mut Nozomi_Core_Map_6, ) -> () {
{
(if (*(&(((*self_369).f_entries).f_end)) < *(&8_usize)) { return { let a26 = nz::int_max(nz::Num::mul((((*self_369).f_entries).f_end), 2_usize, "std/core/map.nz:168:33"), 4_usize, ); resize_370((&mut ((*self_369).f_entries)), a26, ) } });
let mut groups_371: usize = (if (*(&nz::Num::mul((((*self_369).f_entries).f_gaps), 4_usize, "std/core/map.nz:169:21")) > *(&(((*self_369).f_entries).f_end))) { vector_len((&((*self_369).f_tags)), ) } else { nz::int_max(nz::Fits::mul(vector_len((&((*self_369).f_tags)), ), 2_usize, "std/core/map.nz:169:86"), 2_usize, ) });
let mut room_372: u32 = nz::result_expect(nz::int_try_from::<u32>(nz::Num::mul(groups_371, 6_usize, "std/core/map.nz:170:30"), ), { static TEXT: nz::Literal = nz::literal("a Map can't have more than 4 billion entries"); &TEXT.0 }, "std/core/map.nz:170:16");
{ let a27 = nz::int_from::<usize>(room_372, "std/core/map.nz:171:25"); resize_370((&mut ((*self_369).f_entries)), a27, ) };
let new_28 = vector_filled(groups_371, 0_u64, );
((*self_369).f_tags) = new_28;
let new_29 = vector_filled(nz::Num::mul(groups_371, 8_usize, "std/core/map.nz:173:33"), 0_u32, );
((*self_369).f_places) = new_29;
'loop_31: for item_30 in 0_u32..nz::int_truncate_from::<u32>((((*self_369).f_entries).f_end), "std/core/map.nz:175:21") {
let mut place_373 = item_30;
{
let mut hash_375: u64 = hash_319((&(*self_369)), (&((*at_374((&((*self_369).f_entries)), nz::int_from::<usize>(place_373, "std/core/map.nz:177:52"), )).f_key)), );
put_343((&mut (*self_369)), hash_375, place_373, )
};
}

}
}

fn has_table_342(mut self_368: &'_ Nozomi_Core_Map_6, ) -> bool {
(!vector_is_empty((&((*self_368).f_tags)), ))
}

fn Nozomi_Core_Eight_ascii_357(mut bytes_367: u64, ) -> u64 {
((!bytes_367) & nz::Fits::mul(72340172838076673_u64, 128_u64, "std/core/eight.nz:5:25"))
}

fn Nozomi_Core_Eight_replace_359(mut bytes_363: u64, mut i_364: usize, mut byte_365: u64, ) -> u64 {
{
let mut shift_366: u64 = nz::int_from::<u64>(nz::Num::mul(i_364, 8_usize, "std/core/eight.nz:25:24"), "std/core/eight.nz:25:15");
((bytes_363 & (!nz::Int::shl(255_u64, shift_366, "std/core/eight.nz:26:14"))) | nz::Int::shl(byte_365, shift_366, "std/core/eight.nz:26:34"))
}
}

fn Nozomi_Core_Map_tag_of_360(mut hash_362: u64, ) -> u64 {
(nz::int_max(nz::Int::shr(hash_362, 57_u64, "std/core/map.nz:29:33"), 1_u64, ) | 128_u64)
}

fn put_343(mut self_351: &'_ mut Nozomi_Core_Map_6, mut hash_352: u64, mut place_353: u32, ) -> () {
{
let mut last_354: usize = nz::Num::sub(vector_len((&((*self_351).f_tags)), ), 1_usize, "std/core/map.nz:142:16");
let mut group_355: usize = (nz::int_from::<usize>(hash_352, "std/core/map.nz:143:21") & last_354);
let mut step_356: usize = 0_usize;
'loop_32: while (*(&Nozomi_Core_Eight_ascii_357((*nz::inside(&((*self_351).f_tags), group_355, "std/core/map.nz:146:33")), )) == *(&0_u64)) {
{
let new_33 = nz::Int::wrap_add(step_356, 1_usize, "std/core/map.nz:147:14");
step_356 = new_33;
let new_34 = (nz::Int::wrap_add(group_355, step_356, "std/core/map.nz:148:15") & last_354);
group_355 = new_34;

};
}
let mut i_358: usize = Nozomi_Core_Eight_first_224(Nozomi_Core_Eight_ascii_357((*nz::inside(&((*self_351).f_tags), group_355, "std/core/map.nz:150:48")), ), );
let mut index_361_: usize = group_355;
let new_35 = Nozomi_Core_Eight_replace_359((*nz::inside(&((*self_351).f_tags), group_355, "std/core/map.nz:151:48")), i_358, Nozomi_Core_Map_tag_of_360(hash_352, ), );
(*{ let i36 = index_361_; &mut (*nz::inside_mut(&mut ((*self_351).f_tags), i36, "std/core/map.nz:151:15")) }) = new_35;
let new_37 = place_353;
(*{ let i38 = nz::Num::add(nz::Num::mul(group_355, 8_usize, "std/core/map.nz:152:17"), i_358, "std/core/map.nz:152:17"); &mut (*nz::at_mut(&mut ((*self_351).f_places), i38, "std/core/map.nz:152:17")) }) = new_37;

}
}

fn write_347(mut self_348: &'_ mut Block_9, mut i_349: usize, mut item_350: Nozomi_Core_Map_Entry_7, ) -> () {
{
nz::debug_check((*(&i_349) < *(&((*self_348).f_size))), "std/block.nz:12:5");
nz::ptr_write(nz::ptr_add(((*self_348).f_start.cast_mut()), i_349, ), item_350, )
}
}

fn push_344(mut self_345: &'_ mut Nozomi_Core_Entries_8, mut item_346: Nozomi_Core_Map_Entry_7, ) -> () {
{
{ let a39 = ((*self_345).f_end); let a40 = item_346; write_347((&mut ((*self_345).f_block)), a39, a40, ) };
let by_41 = 1_usize;
match &mut ((*self_345).f_end) { place_42 => *place_42 = nz::Num::add(*place_42, by_41, "std/core/entries.nz:28:5") };

}
}

fn add_323(mut self_334: &'_ mut Nozomi_Core_Map_6, mut hash_335: u64, mut key_336: String, mut value_337: u64, ) -> usize {
{
let mut hash_338: u64 = hash_335;
(if is_full_339((&((*self_334).f_entries)), ) { {
make_room_340((&mut (*self_334)), );
let new_43 = hash_319((&(*self_334)), (&key_336), );
hash_338 = new_43;

} });
let mut place_341: usize = (((*self_334).f_entries).f_end);
(if has_table_342((&(*self_334)), ) { { let a44 = hash_338; let a45 = nz::int_truncate_from::<u32>(place_341, "std/core/map.nz:135:42"); put_343((&mut (*self_334)), a44, a45, ) } });
{ let a46 = Nozomi_Core_Map_Entry_7 { f_key: key_336, f_value: value_337, }; push_344((&mut ((*self_334).f_entries)), a46, ) };
place_341
}
}

fn at_mut_331<'p0: 'r, 'in0: 'r, 'r>(mut self_332: &'p0 mut Block_9, mut i_333: usize, ) -> &'r mut Nozomi_Core_Map_Entry_7 {
{
nz::debug_check((*(&i_333) < *(&((*self_332).f_size))), "std/block.nz:37:5");
(&mut (*nz::ptr_place_mut(nz::ptr_add(((*self_332).f_start.cast_mut()), i_333, ), )))
}
}

fn at_mut_328<'p0: 'r, 'in0: 'r, 'r>(mut self_329: &'p0 mut Nozomi_Core_Entries_8, mut i_330: usize, ) -> &'r mut Nozomi_Core_Map_Entry_7 {
at_mut_331((&mut ((*self_329).f_block)), i_330, )
}

fn value_at_325<'p0: 'r, 'in0: 'r, 'r>(mut self_326: &'p0 mut Nozomi_Core_Map_6, mut place_327: usize, ) -> &'r mut u64 {
(&mut ((*at_mut_328((&mut ((*self_326).f_entries)), place_327, )).f_value))
}

fn entry_292<'p0: 'r, 'in0: 'r, 'r>(mut self_316: &'p0 mut Nozomi_Core_Map_6, mut key_317: &'_ String, mut start_318: u64, ) -> &'r mut u64 {
{
let mut hash_320: u64 = hash_319((&(*self_316)), (&(*key_317)), );
let mut place_324: usize = 'm47: { let mut on_48 = place_of_321((&(*self_316)), (&(*key_317)), hash_320, );
match (&on_48) {
Some(_) => {
let Some(b49) = on_48 else { unreachable!() };
let mut place_322 = b49;
break 'm47 place_322;
}
None => {
break 'm47 { let a50 = hash_320; let a51 = nz::clone((&(*key_317)), ); let a52 = start_318; add_323((&mut (*self_316)), a50, a51, a52, ) };
}
_ => unreachable!()
} };
value_at_325((&mut (*self_316)), place_324, )
}
}

fn to_vector_293(mut self_312: &'_ Nozomi_Core_Map_6, ) -> Vector<(String, u64,)> {
{
let mut pairs_313: Vector<(String, u64,)> = nz::vector::<(String, u64,), 0>([]);
'loop_54: for item_53 in ((&(*self_312))).iter() {
let (b55, b56,) = item_53;
let mut key_314 = b55;
let mut value_315 = *b56;
{
{ let a57 = (nz::clone((&(*key_314)), ), nz::clone((&value_315), ), ); vector_push((&mut pairs_313), a57, ) }
};
}
pairs_313
}
}

fn bill_301(mut customer_306: String, mut cents_307: u64, ) -> Bill_1 {
{
let mut shipping_309: Shipping_0 = (if (*(&cents_307) < *(&5000_u64)) { {
let mut field_308_: u64 = 495_u64;
Shipping_0::V_Paid(field_308_, )
} } else { Shipping_0::V_Free });
let mut extra_311: u64 = 'm58: { let mut on_59 = shipping_309;
match (&on_59) {
Shipping_0::V_Free => {
break 'm58 0_u64;
}
Shipping_0::V_Paid(_) => {
let Shipping_0::V_Paid(b60) = on_59 else { unreachable!() };
let mut cents_310 = b60;
break 'm58 cents_310;
}
_ => unreachable!()
} };
Bill_1 { f_customer: customer_306, f_cents: nz::Num::add(cents_307, extra_311, "pricing.nz:21:27"), f_shipping: shipping_309, }
}
}

fn bills_1(mut orders_288: &'_ Vector<::orders::Order>, ) -> Vector<Bill_1> {
let orders_288_items = &orders_288[..];
{
let mut sums_290: Nozomi_Core_Map_6 = new_289();
'loop_62: for item_61 in ((&(*orders_288))).iter() {
let mut order_291 = item_61;
{
(if (*(&((*order_291).status)) == *(&<::orders::Status>::Open)) { {
let by_63 = ((*order_291).cents);
match &mut (*{ let a65 = (&*nz::lend_text(&((&((*order_291).customer)))[..])); let a66 = nz::default::<u64>(); entry_292((&mut sums_290), a65, a66, ) }) { place_64 => *place_64 = nz::Num::add(*place_64, by_63, "pricing.nz:7:35") };

} })
};
}
let mut bills_302: Vector<Bill_1> = nz::items_collect(nz::steps_map((to_vector_293((&sums_290), )).into_iter(), (|mut arg_298_: (String, u64,), | -> Bill_1 { {
let mut let_67 = arg_298_;
let (b68, b69,) = let_67;
let mut customer_299 = b68;
let mut cents_300 = b69;
bill_301(customer_299, cents_300, )
} }), ), );
nz::vector_sort_by((&mut bills_302), (|mut arg_304_: &Bill_1, | -> u64 { {
let mut bill_305: &Bill_1 = arg_304_;
((*bill_305).f_cents)
} }), );
vector_reverse((&mut bills_302), );
bills_302
}
}

fn euros_2(mut cents_287: u64, ) -> String {
{ let mut whole = string_with_capacity(30); let text = &mut whole; text.push_str("€"); match (&nz::Num::div(cents_287, 100_u64, "pricing.nz:23:25")) { v => nz::Show::display(v, text) } text.push_str("."); match (&nz::Num::rem(cents_287, 100_u64, "pricing.nz:23:40")) { v => nz::pad(text, '0', 2, |out| nz::Show::display(v, out)) } whole }
}

fn string_with_capacity(mut size_286: usize, ) -> String {
String { f_utf8: vector_with_capacity(size_286, ), }
}

fn string_of_char(mut c_284: char, ) -> String {
{
let mut text_285: String = string_with_capacity(4_usize, );
string_push((&mut text_285), c_284, );
text_285
}
}

fn string_len(mut self_283: &'_ String, ) -> usize {
vector_len((&((*self_283).f_utf8)), )
}

fn string_is_empty(mut self_282: &'_ String, ) -> bool {
vector_is_empty((&((*self_282).f_utf8)), )
}

fn string_bytes<'p0: 'r, 'in0: 'r, 'r>(mut self_281: &'p0 String, ) -> &'r Vector<u8> {
(&((*self_281).f_utf8))
}

fn string_grow(mut self_278: &'_ mut String, mut more_279: usize, ) -> () {
{
(if (*(&vector_capacity((&((*self_278).f_utf8)), )) > *(&0_usize)) { {
return vector_reserve((&mut ((*self_278).f_utf8)), more_279, );

} });
let mut grown_280: String = string_with_capacity(nz::int_max(nz::int_max(nz::Num::add(string_len((&(*self_278)), ), more_279, "std/core/string.nz:24:41"), nz::Fits::mul(string_len((&(*self_278)), ), 2_usize, "std/core/string.nz:24:63"), ), 16_usize, ), );
{ let a70 = (&((*self_278).f_utf8)); let a71 = 0_usize; let a72 = string_len((&(*self_278)), ); nz::vector_append((&mut (grown_280.f_utf8)), a70, a71, a72, "std/core/string.nz:25:5") };
let new_73 = grown_280;
(*self_278) = new_73;

}
}

fn string_push_str(mut self_276: &'_ mut String, mut text_277: &'_ String, ) -> () {
{ let a74 = (&(*text_277)); let a75 = 0_usize; let a76 = string_len(text_277, ); string_push_part((&mut (*self_276)), a74, a75, a76, ) }
}

#[inline(always)]
fn string_push(mut self_272: &'_ mut String, mut c_273: char, ) -> () {
{
let mut code_274: u32 = nz::int_from::<u32>(c_273, "std/core/string.nz:31:16");
let mut room_275: usize = (if (*(&code_274) < *(&128_u32)) { 1_usize } else { 4_usize });
(if (*(&nz::Fits::add(string_len((&(*self_272)), ), room_275, "std/core/string.nz:33:8")) > *(&vector_capacity((&((*self_272).f_utf8)), ))) { string_grow((&mut (*self_272)), room_275, ) });
{
(if (*(&code_274) < *(&128_u32)) { { let a77 = nz::int_truncate_from::<u8>(code_274, "std/core/string.nz:37:47"); vector_fill_next((&mut ((*self_272).f_utf8)), a77, ) } } else { string_push_wide((&mut (*self_272)), code_274, ) })
}
}
}

fn later_270(mut bits_271: u32, ) -> u8 {
(nz::int_truncate_from::<u8>((bits_271 & 63_u32), "std/core/string.nz:42:29") | 128_u8)
}

fn string_push_wide(mut self_268: &'_ mut String, mut code_269: u32, ) -> () {
{
{
(if (*(&code_269) < *(&2048_u32)) { {
{ let a78 = (nz::int_truncate_from::<u8>(nz::Int::shr(code_269, 6_u32, "std/core/string.nz:47:47"), "std/core/string.nz:47:30") | 192_u8); vector_fill_next((&mut ((*self_268).f_utf8)), a78, ) }
} } else { (if (*(&code_269) < *(&65536_u32)) { {
{ let a79 = (nz::int_truncate_from::<u8>(nz::Int::shr(code_269, 12_u32, "std/core/string.nz:49:47"), "std/core/string.nz:49:30") | 224_u8); vector_fill_next((&mut ((*self_268).f_utf8)), a79, ) };
{ let a80 = later_270(nz::Int::shr(code_269, 6_u32, "std/core/string.nz:50:36"), ); vector_fill_next((&mut ((*self_268).f_utf8)), a80, ) }
} } else { {
{ let a81 = (nz::int_truncate_from::<u8>(nz::Int::shr(code_269, 18_u32, "std/core/string.nz:52:47"), "std/core/string.nz:52:30") | 240_u8); vector_fill_next((&mut ((*self_268).f_utf8)), a81, ) };
{ let a82 = later_270(nz::Int::shr(code_269, 12_u32, "std/core/string.nz:53:36"), ); vector_fill_next((&mut ((*self_268).f_utf8)), a82, ) };
{ let a83 = later_270(nz::Int::shr(code_269, 6_u32, "std/core/string.nz:54:36"), ); vector_fill_next((&mut ((*self_268).f_utf8)), a83, ) }
} }) });
{ let a84 = later_270(code_269, ); vector_fill_next((&mut ((*self_268).f_utf8)), a84, ) }
}
}
}

fn string_width_at(mut self_265: &'_ String, mut at_266: usize, ) -> usize {
{
let mut first_267: u8 = (*nz::at(&((*self_265).f_utf8), at_266, "std/core/string.nz:59:27"));
(if (*(&first_267) < *(&128_u8)) { 1_usize } else { (if (*(&first_267) < *(&224_u8)) { 2_usize } else { (if (*(&first_267) < *(&240_u8)) { 3_usize } else { 4_usize }) }) })
}
}

fn string_char_at(mut self_262: &'_ String, mut at_263: usize, ) -> char {
{
let mut first_264: u8 = (*nz::at(&((*self_262).f_utf8), at_263, "std/core/string.nz:66:27"));
(if (*(&first_264) < *(&128_u8)) { nz::char_from(first_264, "std/core/string.nz:67:26") } else { string_wide_char_at(self_262, at_263, ) })
}
}

fn later_259(mut i_261: usize, mut self_256: &'_ String, mut at_257: usize, ) -> u32 {
nz::int_from::<u32>(((*nz::at(&((*self_256).f_utf8), nz::Num::add(at_257, i_261, "std/core/string.nz:72:48"), "std/core/string.nz:72:48")) & 63_u8), "std/core/string.nz:72:28")
}

fn string_wide_char_at(mut self_256: &'_ String, mut at_257: usize, ) -> char {
{
let mut first_258: u32 = nz::int_from::<u32>((*nz::at(&((*self_256).f_utf8), at_257, "std/core/string.nz:71:36")), "std/core/string.nz:71:17");
let mut code_260: u32 = 'm85: { let mut on_86 = string_width_at(self_256, at_257, );
match (&on_86) {
2 => {
break 'm85 (nz::Int::shl((first_258 & 31_u32), 6_u32, "std/core/string.nz:74:14") | later_259(1_usize, self_256, at_257, ));
}
3 => {
break 'm85 ((nz::Int::shl((first_258 & 15_u32), 12_u32, "std/core/string.nz:75:14") | nz::Int::shl(later_259(1_usize, self_256, at_257, ), 6_u32, "std/core/string.nz:75:41")) | later_259(2_usize, self_256, at_257, ));
}
_ => {
break 'm85 (((nz::Int::shl((first_258 & 7_u32), 18_u32, "std/core/string.nz:76:14") | nz::Int::shl(later_259(1_usize, self_256, at_257, ), 12_u32, "std/core/string.nz:76:41")) | nz::Int::shl(later_259(2_usize, self_256, at_257, ), 6_u32, "std/core/string.nz:76:60")) | later_259(3_usize, self_256, at_257, ));
}
_ => unreachable!()
} };
nz::result_unwrap(nz::char_try_from(code_260, ), "std/core/string.nz:77:5")
}
}

fn string_space_at(mut self_253: &'_ String, mut at_254: usize, ) -> bool {
{
let mut first_255: u8 = (*nz::at(&((*self_253).f_utf8), at_254, "std/core/string.nz:82:27"));
(if (*(&first_255) < *(&128_u8)) { ((*(&first_255) == *(&32_u8)) | ((*(&first_255) >= *(&9_u8)) & (*(&first_255) <= *(&13_u8)))) } else { nz::char_is_whitespace(string_wide_char_at(self_253, at_254, ), ) })
}
}

fn string_start_of_last(mut self_250: &'_ String, mut end_251: usize, ) -> usize {
{
let mut at_252: usize = nz::Num::sub(end_251, 1_usize, "std/core/string.nz:88:18");
'loop_87: while (*(&((*nz::at(&((*self_250).f_utf8), at_252, "std/core/string.nz:90:22")) & 192_u8)) == *(&128_u8)) {
{
let by_88 = 1_usize;
match &mut at_252 { place_89 => *place_89 = nz::Num::sub(*place_89, by_88, "std/core/string.nz:91:7") };

};
}
at_252
}
}

fn string_chars(mut self_245: &'_ String, ) -> Vector<char> {
{
let mut chars_246: Vector<char> = vector_with_capacity(string_len(self_245, ), );
let mut at_247: usize = 0_usize;
'loop_90: while (*(&at_247) < *(&string_len(self_245, ))) {
{
let mut width_248: usize = string_width_at(self_245, at_247, );
let mut c_249: char = (if (*(&width_248) == *(&1_usize)) { nz::char_from((*nz::inside(&((*self_245).f_utf8), at_247, "std/core/string.nz:101:54")), "std/core/string.nz:101:34") } else { string_wide_char_at(self_245, at_247, ) });
vector_fill_next((&mut chars_246), c_249, );
let by_91 = width_248;
match &mut at_247 { place_92 => *place_92 = nz::Num::add(*place_92, by_91, "std/core/string.nz:104:7") };

};
}
chars_246
}
}

fn string_part(mut self_241: &'_ String, mut start_242: usize, mut end_243: usize, ) -> String {
{
let mut part_244: String = string_with_capacity(nz::Num::sub(end_243, start_242, "std/core/string.nz:110:39"), );
{ let a93 = (&((*self_241).f_utf8)); let a94 = start_242; let a95 = end_243; nz::vector_append((&mut (part_244.f_utf8)), a93, a94, a95, "std/core/string.nz:111:5") };
part_244
}
}

fn string_trim(mut self_239: &'_ String, ) -> String {
{
let mut start_240: usize = string_spaces_before(self_239, );
string_part(self_239, start_240, string_end_of_text(self_239, start_240, ), )
}
}

fn string_trim_start(mut self_238: &'_ String, ) -> String {
string_part(self_238, string_spaces_before(self_238, ), string_len(self_238, ), )
}

fn string_trim_end(mut self_237: &'_ String, ) -> String {
string_part(self_237, 0_usize, string_end_of_text(self_237, 0_usize, ), )
}

fn string_spaces_before(mut self_235: &'_ String, ) -> usize {
{
let mut start_236: usize = 0_usize;
'loop_96: while ((*(&start_236) < *(&string_len(self_235, ))) && string_space_at(self_235, start_236, )) {
{
let by_97 = string_width_at(self_235, start_236, );
match &mut start_236 { place_98 => *place_98 = nz::Num::add(*place_98, by_97, "std/core/string.nz:125:7") };

};
}
start_236
}
}

fn string_end_of_text(mut self_231: &'_ String, mut start_232: usize, ) -> usize {
{
let mut end_233: usize = string_len(self_231, );
'loop_99: while (*(&start_232) < *(&end_233)) {
{
let mut last_234: usize = string_start_of_last(self_231, end_233, );
(if (!string_space_at(self_231, last_234, )) { break 'loop_99 });
let new_100 = last_234;
end_233 = new_100;

};
}
end_233
}
}

fn string_next_word(mut self_227: &'_ String, mut at_228: usize, ) -> Option<(usize, usize,)> {
{
let mut start_229: usize = at_228;
'loop_101: while ((*(&start_229) < *(&string_len(self_227, ))) && string_space_at(self_227, start_229, )) {
{
let by_102 = string_width_at(self_227, start_229, );
match &mut start_229 { place_103 => *place_103 = nz::Num::add(*place_103, by_102, "std/core/string.nz:145:7") };

};
}
(if (*(&start_229) == *(&string_len(self_227, ))) { return <Option<(usize, usize,)>>::None });
let mut end_230: usize = string_skip_letters(self_227, start_229, );
'loop_104: while ((*(&end_230) < *(&string_len(self_227, ))) && (!string_space_at(self_227, end_230, ))) {
{
let new_105 = string_skip_letters(self_227, nz::Num::add(end_230, string_width_at(self_227, end_230, ), "std/core/string.nz:151:31"), );
end_230 = new_105;

};
}
<Option<(usize, usize,)>>::Some((start_229, end_230, ), )
}
}

fn Nozomi_Core_Eight_maybe_space_222(mut bytes_226: u64, ) -> u64 {
((nz::Num::sub(nz::Fits::mul(72340172838076673_u64, 160_u64, "std/core/eight.nz:17:40"), (bytes_226 & (!nz::Fits::mul(72340172838076673_u64, 128_u64, "std/core/eight.nz:5:25"))), "std/core/eight.nz:17:39") | bytes_226) & nz::Fits::mul(72340172838076673_u64, 128_u64, "std/core/eight.nz:5:25"))
}

fn Nozomi_Core_Eight_first_224(mut answer_225: u64, ) -> usize {
nz::int_from::<usize>(nz::Num::div(nz::trailing_zeros(answer_225, ), 8_u32, "std/core/eight.nz:20:46"), "std/core/eight.nz:20:35")
}

fn string_skip_letters(mut self_219: &'_ String, mut from_220: usize, ) -> usize {
{
let mut at_221: usize = from_220;
'loop_106: while (*(&nz::Num::add(at_221, 8_usize, "std/core/string.nz:159:11")) <= *(&string_len(self_219, ))) {
{
let mut spaces_223: u64 = Nozomi_Core_Eight_maybe_space_222(nz::eight_bytes((&((*self_219).f_utf8)), at_221, ), );
(if (*(&spaces_223) != *(&0_u64)) { return nz::Num::add(at_221, Nozomi_Core_Eight_first_224(spaces_223, ), "std/core/string.nz:161:14") });
let by_107 = 8_usize;
match &mut at_221 { place_108 => *place_108 = nz::Fits::add(*place_108, by_107, "std/core/string.nz:162:7") };

};
}
at_221
}
}

fn string_words(mut self_214: &'_ String, ) -> Vector<String> {
{
let mut words_215: Vector<String> = nz::vector::<String, 0>([]);
let mut at_216: usize = 0_usize;
'loop_109: loop {
{
let mut let_110 = string_next_word(self_214, at_216, );
if !(matches!((&let_110), Some(t111))) { {
break 'loop_109;

} }
let Some(b112) = let_110 else { unreachable!() };
let (b113, b114,) = b112;
let mut start_217 = b113;
let mut end_218 = b114;
{ let a115 = string_part(self_214, start_217, end_218, ); vector_push((&mut words_215), a115, ) };
let new_116 = end_218;
at_216 = new_116;

};
}
words_215
}
}

fn string_next_line(mut self_210: &'_ String, mut at_211: usize, mut newline_212: &'_ String, ) -> Option<(usize, usize,)> {
{
(if (*(&at_211) == *(&string_len(self_210, ))) { return <Option<(usize, usize,)>>::None });
let mut let_117 = string_find_from(self_210, at_211, (&(*newline_212)), );
if !(matches!((&let_117), Some(t118))) { {
return <Option<(usize, usize,)>>::Some((string_len(self_210, ), string_len(self_210, ), ), );

} }
let Some(b119) = let_117 else { unreachable!() };
let mut end_213 = b119;
(if ((*(&at_211) < *(&end_213)) && (*(&(*nz::at(&((*self_210).f_utf8), nz::Fits::sub(end_213, 1_usize, "std/core/string.nz:182:30"), "std/core/string.nz:182:30"))) == *(&13_u8))) { <Option<(usize, usize,)>>::Some((nz::Fits::sub(end_213, 1_usize, "std/core/string.nz:182:56"), nz::Num::add(end_213, 1_usize, "std/core/string.nz:182:65"), ), ) } else { <Option<(usize, usize,)>>::Some((end_213, nz::Num::add(end_213, 1_usize, "std/core/string.nz:182:90"), ), ) })
}
}

fn string_lines(mut self_204: &'_ String, ) -> Vector<String> {
{
let mut lines_205: Vector<String> = nz::vector::<String, 0>([]);
let mut newline_206: String = string_of_char('\n', );
let mut start_207: usize = 0_usize;
'loop_120: loop {
{
let mut let_121 = string_next_line(self_204, start_207, (&newline_206), );
if !(matches!((&let_121), Some(t122))) { {
break 'loop_120;

} }
let Some(b123) = let_121 else { unreachable!() };
let (b124, b125,) = b123;
let mut end_208 = b124;
let mut after_209 = b125;
{ let a126 = string_part(self_204, start_207, end_208, ); vector_push((&mut lines_205), a126, ) };
let new_127 = after_209;
start_207 = new_127;

};
}
lines_205
}
}

fn string_same_at(mut self_200: &'_ String, mut at_201: usize, mut text_202: &'_ String, ) -> usize {
{
'loop_129: for item_128 in 0_usize..string_len(text_202, ) {
let mut i_203 = item_128;
{
(if (*(&(*nz::at(&((*self_200).f_utf8), nz::Num::add(at_201, i_203, "std/core/string.nz:199:29"), "std/core/string.nz:199:29"))) != *(&(*nz::inside(&((*text_202).f_utf8), i_203, "std/core/string.nz:199:50")))) { return i_203 });

};
}
string_len(text_202, )
}
}

fn string_has_at(mut self_197: &'_ String, mut at_198: usize, mut text_199: &'_ String, ) -> bool {
(*(&string_same_at(self_197, at_198, (&(*text_199)), )) == *(&string_len(text_199, )))
}

fn string_starts_with(mut self_195: &'_ String, mut text_196: &'_ String, ) -> bool {
((*(&string_len(text_196, )) <= *(&string_len(self_195, ))) && string_has_at(self_195, 0_usize, (&(*text_196)), ))
}

fn string_ends_with(mut self_193: &'_ String, mut text_194: &'_ String, ) -> bool {
((*(&string_len(text_194, )) <= *(&string_len(self_193, ))) && string_has_at(self_193, nz::Num::sub(string_len(self_193, ), string_len(text_194, ), "std/core/string.nz:206:75"), (&(*text_194)), ))
}

fn string_find_from(mut self_180: &'_ String, mut start_181: usize, mut text_182: &'_ String, ) -> Option<usize> {
{
(if (*(&nz::Num::add(start_181, string_len(text_182, ), "std/core/string.nz:211:20")) > *(&string_len(self_180, ))) { return <Option<usize>>::None });
(if string_is_empty(text_182, ) { return <Option<usize>>::Some(start_181, ) });
let mut let_130 = ((*nz::at(&((*text_182).f_utf8), 0_usize, "std/core/string.nz:213:36")), (*nz::inside(&((*text_182).f_utf8), nz::Num::sub(string_len(text_182, ), 1_usize, "std/core/string.nz:213:50"), "std/core/string.nz:213:50")), );
let (b131, b132,) = let_130;
let mut first_183 = b131;
let mut last_184 = b132;
let mut let_133 = (nz::Num::sub(string_len(text_182, ), 1_usize, "std/core/string.nz:214:30"), nz::Fits::add(nz::Num::sub(string_len(self_180, ), string_len(text_182, ), "std/core/string.nz:214:44"), 1_usize, "std/core/string.nz:214:44"), );
let (b134, b135,) = let_133;
let mut to_last_185 = b134;
let mut places_186 = b135;
(if (*(&nz::Fits::add(start_181, 16_usize, "std/core/string.nz:215:50")) > *(&places_186)) { return string_find_in_few(self_180, start_181, places_186, (&(*text_182)), ) });
let mut at_187: usize = start_181;
let mut effort_188: usize = 0_usize;
'loop_136: loop {
{
'loop_137: while ((*(&nz::Num::add(at_187, 64_usize, "std/core/string.nz:220:13")) <= *(&places_186)) && (!string_may_start(self_180, at_187, to_last_185, first_183, last_184, ))) {
{
let by_138 = 64_usize;
match &mut at_187 { place_139 => *place_139 = nz::Fits::add(*place_139, by_138, "std/core/string.nz:221:9") };

};
}
let new_140 = nz::int_min(at_187, nz::Fits::sub(places_186, 16_usize, "std/core/string.nz:224:19"), );
at_187 = new_140;
let mut firsts_189: nz::Flags<16> = nz::lanes_equal(nz::lanes_load::<u8, 16>((&((*self_180).f_utf8)), at_187, "std/core/string.nz:225:20"), nz::lanes_all::<u8, 16>(first_183, ), );
let mut lasts_190: nz::Flags<16> = nz::lanes_equal(nz::lanes_load::<u8, 16>((&((*self_180).f_utf8)), nz::Num::add(at_187, to_last_185, "std/core/string.nz:226:41"), "std/core/string.nz:226:19"), nz::lanes_all::<u8, 16>(last_184, ), );
'loop_142: for item_141 in (nz::lanes_each_place((firsts_189 & lasts_190), )).into_iter() {
let mut i_191 = item_141;
{
let mut same_192: usize = string_same_at(self_180, nz::Num::add(at_187, i_191, "std/core/string.nz:229:33"), (&(*text_182)), );
(if (*(&same_192) == *(&string_len(text_182, ))) { return <Option<usize>>::Some(nz::Num::add(at_187, i_191, "std/core/string.nz:230:21"), ) });
let by_143 = same_192;
match &mut effort_188 { place_144 => *place_144 = nz::Num::add(*place_144, by_143, "std/core/string.nz:231:9") };

};
}
(if (*(&nz::Fits::add(at_187, 16_usize, "std/core/string.nz:233:16")) == *(&places_186)) { break 'loop_136 });
let by_145 = 16_usize;
match &mut at_187 { place_146 => *place_146 = nz::Fits::add(*place_146, by_145, "std/core/string.nz:234:7") };
(if (*(&effort_188) > *(&nz::Num::add(nz::Num::sub(at_187, start_181, "std/core/string.nz:235:53"), 1000_usize, "std/core/string.nz:235:53"))) { return string_find_steadily(self_180, at_187, (&(*text_182)), ) });

};
}
<Option<usize>>::None
}
}

fn string_find_in_few(mut self_175: &'_ String, mut start_176: usize, mut places_177: usize, mut text_178: &'_ String, ) -> Option<usize> {
{
(if (*(&nz::Num::add(start_176, 8_usize, "std/core/string.nz:240:51")) <= *(&places_177)) { return string_find_in_some(self_175, start_176, places_177, (&(*text_178)), ) });
'loop_148: for item_147 in start_176..places_177 {
let mut at_179 = item_147;
{
(if string_has_at(self_175, at_179, (&(*text_178)), ) { return <Option<usize>>::Some(at_179, ) });

};
}
<Option<usize>>::None
}
}

fn string_find_in_some(mut self_165: &'_ String, mut start_166: usize, mut places_167: usize, mut text_168: &'_ String, ) -> Option<usize> {
{
let mut let_149 = ((*nz::at(&((*text_168).f_utf8), 0_usize, "std/core/string.nz:249:36")), (*nz::inside(&((*text_168).f_utf8), nz::Num::sub(string_len(text_168, ), 1_usize, "std/core/string.nz:249:50"), "std/core/string.nz:249:50")), );
let (b150, b151,) = let_149;
let mut first_169 = b150;
let mut last_170 = b151;
let mut at_171: usize = start_166;
'loop_152: loop {
{
let mut firsts_172: nz::Flags<8> = nz::lanes_equal(nz::lanes_load::<u8, 8>((&((*self_165).f_utf8)), at_171, "std/core/string.nz:253:20"), nz::lanes_all::<u8, 8>(first_169, ), );
let mut lasts_173: nz::Flags<8> = nz::lanes_equal(nz::lanes_load::<u8, 8>((&((*self_165).f_utf8)), nz::Num::sub(nz::Num::add(at_171, string_len(text_168, ), "std/core/string.nz:254:41"), 1_usize, "std/core/string.nz:254:40"), "std/core/string.nz:254:19"), nz::lanes_all::<u8, 8>(last_170, ), );
'loop_154: for item_153 in (nz::lanes_each_place((firsts_172 & lasts_173), )).into_iter() {
let mut i_174 = item_153;
{
(if string_has_at(self_165, nz::Num::add(at_171, i_174, "std/core/string.nz:257:45"), (&(*text_168)), ) { return <Option<usize>>::Some(nz::Num::add(at_171, i_174, "std/core/string.nz:257:21"), ) });

};
}
(if (*(&nz::Num::add(at_171, 8_usize, "std/core/string.nz:259:22")) == *(&places_167)) { return <Option<usize>>::None });
let new_155 = nz::Num::sub(places_167, 8_usize, "std/core/string.nz:260:12");
at_171 = new_155;

};
}
<Option<usize>>::None
}
}

fn string_may_start(mut self_158: &'_ String, mut at_159: usize, mut to_last_160: usize, mut first_161: u8, mut last_162: u8, ) -> bool {
{
let mut firsts_163: nz::Flags<64> = nz::lanes_equal(nz::lanes_load::<u8, 64>((&((*self_158).f_utf8)), at_159, "std/core/string.nz:267:18"), nz::lanes_all::<u8, 64>(first_161, ), );
let mut lasts_164: nz::Flags<64> = nz::lanes_equal(nz::lanes_load::<u8, 64>((&((*self_158).f_utf8)), nz::Num::add(at_159, to_last_160, "std/core/string.nz:268:39"), "std/core/string.nz:268:17"), nz::lanes_all::<u8, 64>(last_162, ), );
nz::lanes_any((firsts_163 & lasts_164), )
}
}

fn string_find_steadily(mut self_151: &'_ String, mut start_152: usize, mut text_153: &'_ String, ) -> Option<usize> {
{
let mut again_154: Vector<usize> = nz::vector([0_usize, ]);
let mut same_155: usize = 0_usize;
'loop_157: for item_156 in 1_usize..string_len(text_153, ) {
let mut i_156 = item_156;
{
'loop_158: while ((*(&same_155) > *(&0_usize)) && (*(&(*nz::inside(&((*text_153).f_utf8), i_156, "std/core/string.nz:279:35"))) != *(&(*nz::at(&((*text_153).f_utf8), same_155, "std/core/string.nz:279:51"))))) {
{
let new_159 = (*nz::at(&again_154, nz::Fits::sub(same_155, 1_usize, "std/core/string.nz:280:22"), "std/core/string.nz:280:22"));
same_155 = new_159;

};
}
(if (*(&(*nz::inside(&((*text_153).f_utf8), i_156, "std/core/string.nz:282:20"))) == *(&(*nz::at(&((*text_153).f_utf8), same_155, "std/core/string.nz:282:36")))) { {
let by_160 = 1_usize;
match &mut same_155 { place_161 => *place_161 = nz::Num::add(*place_161, by_160, "std/core/string.nz:282:47") };

} });
vector_push((&mut again_154), same_155, )
};
}
let new_162 = 0_usize;
same_155 = new_162;
'loop_164: for item_163 in start_152..string_len(self_151, ) {
let mut at_157 = item_163;
{
'loop_165: while ((*(&same_155) > *(&0_usize)) && (*(&(*nz::inside(&((*self_151).f_utf8), at_157, "std/core/string.nz:288:35"))) != *(&(*nz::at(&((*text_153).f_utf8), same_155, "std/core/string.nz:288:52"))))) {
{
let new_166 = (*nz::at(&again_154, nz::Fits::sub(same_155, 1_usize, "std/core/string.nz:289:22"), "std/core/string.nz:289:22"));
same_155 = new_166;

};
}
(if (*(&(*nz::inside(&((*self_151).f_utf8), at_157, "std/core/string.nz:291:20"))) == *(&(*nz::at(&((*text_153).f_utf8), same_155, "std/core/string.nz:291:37")))) { {
let by_167 = 1_usize;
match &mut same_155 { place_168 => *place_168 = nz::Num::add(*place_168, by_167, "std/core/string.nz:291:48") };

} });
(if (*(&same_155) == *(&string_len(text_153, ))) { return <Option<usize>>::Some(nz::Num::sub(nz::Fits::add(at_157, 1_usize, "std/core/string.nz:292:20"), same_155, "std/core/string.nz:292:19"), ) });

};
}
<Option<usize>>::None
}
}

fn string_find(mut self_149: &'_ String, mut text_150: &'_ String, ) -> Option<usize> {
string_find_from(self_149, 0_usize, (&(*text_150)), )
}

fn string_get(mut self_144: &'_ String, mut range_145: nz::Range<usize>, ) -> Option<String> {
{
let mut let_169 = ((range_145).start, (range_145).end, );
let (b170, b171,) = let_169;
let mut start_146 = b170;
let mut end_147 = b171;
let mut is_inside_148: bool = ((*(&start_146) <= *(&end_147)) && (*(&end_147) <= *(&string_len(self_144, ))));
(if ((is_inside_148 && string_is_edge(self_144, start_146, )) && string_is_edge(self_144, end_147, )) { <Option<String>>::Some(string_part(self_144, start_146, end_147, ), ) } else { <Option<String>>::None })
}
}

fn string_is_edge(mut self_142: &'_ String, mut at_143: usize, ) -> bool {
((*(&at_143) == *(&string_len(self_142, ))) || (*(&((*nz::at(&((*self_142).f_utf8), at_143, "std/core/string.nz:304:64")) & 192_u8)) != *(&128_u8)))
}

fn string_contains(mut self_140: &'_ String, mut text_141: &'_ String, ) -> bool {
nz::option_is_some((&string_find(self_140, (&(*text_141)), )), )
}

fn string_places_of(mut self_135: &'_ String, mut text_136: &'_ String, ) -> Vector<usize> {
{
let mut places_137: Vector<usize> = nz::vector::<usize, 0>([]);
let mut start_138: usize = 0_usize;
'loop_172: while (*(&start_138) <= *(&string_len(self_135, ))) {
{
let mut let_173 = string_find_from(self_135, start_138, (&(*text_136)), );
if !(matches!((&let_173), Some(t174))) { {
break 'loop_172;

} }
let Some(b175) = let_173 else { unreachable!() };
let mut at_139 = b175;
vector_push((&mut places_137), at_139, );
let new_176 = nz::Num::add(at_139, string_len(text_136, ), "std/core/string.nz:317:15");
start_138 = new_176;
(if string_is_empty(text_136, ) { {
let by_177 = (if (*(&at_139) < *(&string_len(self_135, ))) { string_width_at(self_135, at_139, ) } else { 1_usize });
match &mut start_138 { place_178 => *place_178 = nz::Num::add(*place_178, by_177, "std/core/string.nz:318:29") };

} })
};
}
places_137
}
}

fn string_split(mut self_130: &'_ String, mut separator_131: &'_ String, ) -> Vector<String> {
{
(if (*(&string_len(separator_131, )) == *(&1_usize)) { return string_split_at_byte(self_130, (*nz::at(&((*separator_131).f_utf8), 0_usize, "std/core/string.nz:323:46")), ) });
let mut parts_132: Vector<String> = nz::vector::<String, 0>([]);
let mut start_133: usize = 0_usize;
'loop_180: for item_179 in (string_places_of(self_130, (&(*separator_131)), )).into_iter() {
let mut at_134 = item_179;
{
{ let a181 = string_part(self_130, start_133, at_134, ); vector_push((&mut parts_132), a181, ) };
let new_182 = nz::Num::add(at_134, string_len(separator_131, ), "std/core/string.nz:329:15");
start_133 = new_182;

};
}
{ let a183 = string_part(self_130, start_133, string_len(self_130, ), ); vector_push((&mut parts_132), a183, ) };
parts_132
}
}

fn string_split_at_byte(mut self_122: &'_ String, mut byte_123: u8, ) -> Vector<String> {
{
let mut parts_124: Vector<String> = vector_with_capacity(nz::int_min(nz::Fits::add(string_len(self_122, ), 1_usize, "std/core/string.nz:338:57"), 8_usize, ), );
let mut start_125: usize = 0_usize;
let mut at_126: usize = 0_usize;
'loop_184: while (*(&nz::Fits::add(at_126, 16_usize, "std/core/string.nz:342:11")) <= *(&string_len(self_122, ))) {
{
let mut cuts_127: nz::Flags<16> = nz::lanes_equal(nz::lanes_load::<u8, 16>((&((*self_122).f_utf8)), at_126, "std/core/string.nz:343:18"), nz::lanes_all::<u8, 16>(byte_123, ), );
'loop_186: for item_185 in (nz::lanes_each_place(cuts_127, )).into_iter() {
let mut i_128 = item_185;
{
{ let a187 = string_part(self_122, start_125, nz::Num::add(at_126, i_128, "std/core/string.nz:346:37"), ); vector_push((&mut parts_124), a187, ) };
let new_188 = nz::Num::add(nz::Num::add(at_126, i_128, "std/core/string.nz:347:17"), 1_usize, "std/core/string.nz:347:17");
start_125 = new_188;

};
}
let by_189 = 16_usize;
match &mut at_126 { place_190 => *place_190 = nz::Fits::add(*place_190, by_189, "std/core/string.nz:349:7") };
'loop_191: while (((*(&at_126) >= *(&nz::Num::add(start_125, 64_usize, "std/core/string.nz:351:19"))) && (*(&nz::Fits::add(at_126, 64_usize, "std/core/string.nz:351:33")) <= *(&string_len(self_122, )))) && (!nz::lanes_any(nz::lanes_equal(nz::lanes_load::<u8, 64>((&((*self_122).f_utf8)), at_126, "std/core/string.nz:351:58"), nz::lanes_all::<u8, 64>(byte_123, ), ), ))) {
{
let by_192 = 64_usize;
match &mut at_126 { place_193 => *place_193 = nz::Fits::add(*place_193, by_192, "std/core/string.nz:352:9") };

};
}

};
}
'loop_195: for item_194 in at_126..string_len(self_122, ) {
let mut end_129 = item_194;
{
(if (*(&(*nz::inside(&((*self_122).f_utf8), end_129, "std/core/string.nz:355:20"))) == *(&byte_123)) { {
{ let a196 = string_part(self_122, start_125, end_129, ); vector_push((&mut parts_124), a196, ) };
let new_197 = nz::Fits::add(end_129, 1_usize, "std/core/string.nz:357:17");
start_125 = new_197;

} })
};
}
{ let a198 = string_part(self_122, start_125, string_len(self_122, ), ); vector_push((&mut parts_124), a198, ) };
parts_124
}
}

fn string_replace(mut self_116: &'_ String, mut old_117: &'_ String, mut new_118: &'_ String, ) -> String {
{
let mut all_119: String = string_with_capacity(string_len(self_116, ), );
let mut start_120: usize = 0_usize;
'loop_200: for item_199 in (string_places_of(self_116, (&(*old_117)), )).into_iter() {
let mut at_121 = item_199;
{
{ let a201 = (&(*self_116)); let a202 = start_120; let a203 = at_121; string_push_part((&mut all_119), a201, a202, a203, ) };
{ let a204 = (&(*new_118)); string_push_str((&mut all_119), a204, ) };
let new_205 = nz::Num::add(at_121, string_len(old_117, ), "std/core/string.nz:369:15");
start_120 = new_205;

};
}
{ let a206 = (&(*self_116)); let a207 = start_120; let a208 = string_len(self_116, ); string_push_part((&mut all_119), a206, a207, a208, ) };
all_119
}
}

fn string_push_part(mut self_111: &'_ mut String, mut text_112: &'_ String, mut start_113: usize, mut end_114: usize, ) -> () {
{
let mut size_115: usize = nz::Num::sub(end_114, start_113, "std/core/string.nz:375:16");
(if (*(&nz::Num::add(string_len((&(*self_111)), ), size_115, "std/core/string.nz:376:8")) > *(&vector_capacity((&((*self_111).f_utf8)), ))) { string_grow((&mut (*self_111)), size_115, ) });
{ let a209 = (&((*text_112).f_utf8)); let a210 = start_113; let a211 = end_114; nz::vector_append((&mut ((*self_111).f_utf8)), a209, a210, a211, "std/core/string.nz:377:5") }
}
}

fn string_repeat(mut self_107: &'_ String, mut count_108: usize, ) -> String {
{
let mut size_109: usize = nz::Num::mul(string_len(self_107, ), count_108, "std/core/string.nz:380:16");
let mut all_110: String = string_with_capacity(size_109, );
(if (*(&count_108) > *(&0_usize)) { { let a212 = (&(*self_107)); string_push_str((&mut all_110), a212, ) } });
'loop_213: while (*(&string_len((&all_110), )) < *(&size_109)) {
{
{ let a214 = nz::int_min(string_len((&all_110), ), nz::Num::sub(size_109, string_len((&all_110), ), "std/core/string.nz:385:40"), ); vector_append_own((&mut (all_110.f_utf8)), a214, ) }
};
}
all_110
}
}

fn string_clone(mut self_106: &'_ String, ) -> String {
string_part(self_106, 0_usize, string_len(self_106, ), )
}

fn string_drop(mut self_105: &'_ mut String, ) -> () {
vector_forget_items((&mut ((*self_105).f_utf8)), )
}

fn vector_new<T>() -> Vector<T> {
vector_with_capacity(0_usize, )
}

fn vector_with_capacity<T>(mut size_104: usize, ) -> Vector<T> {
Vector { f_block: new_4(size_104, ), f_count: 0_usize, items: std::marker::PhantomData }
}

fn vector_len<T>(mut self_103: &'_ Vector<T>, ) -> usize {
((*self_103).f_count)
}

fn vector_capacity<T>(mut self_102: &'_ Vector<T>, ) -> usize {
len_89((&((*self_102).f_block)), )
}

fn vector_is_empty<T>(mut self_101: &'_ Vector<T>, ) -> bool {
(*(&((*self_101).f_count)) == *(&0_usize))
}

fn vector_push<T>(mut self_99: &'_ mut Vector<T>, mut item_100: T, ) -> () {
{
(if (*(&((*self_99).f_count)) == *(&len_89((&((*self_99).f_block)), ))) { { let a215 = Nozomi_Core_Vector_next_size_91(((*self_99).f_count), nz::Num::add(((*self_99).f_count), 1_usize, "std/core/vector.nz:21:82"), ); resize_90((&mut ((*self_99).f_block)), a215, ) } });
vector_fill_next((&mut (*self_99)), item_100, )
}
}

fn vector_fill_next<T>(mut self_97: &'_ mut Vector<T>, mut item_98: T, ) -> () {
{
{ let a216 = ((*self_97).f_count); let a217 = item_98; write_7((&mut ((*self_97).f_block)), a216, a217, ) };
let by_218 = 1_usize;
match &mut ((*self_97).f_count) { place_219 => *place_219 = nz::Num::add(*place_219, by_218, "std/core/vector.nz:29:5") };

}
}

fn len_89<T>(mut self_96: &'_ Block<T>, ) -> usize {
((*self_96).f_size)
}

fn resize_90<T>(mut self_94: &'_ mut Block<T>, mut size_95: usize, ) -> () {
{
let new_220 = nz::resize(((*self_94).f_start.as_ptr()), ((*self_94).f_size), size_95, );
((*self_94).f_start) = nz::start_of(new_220);
let new_221 = size_95;
((*self_94).f_size) = new_221;

}
}

fn Nozomi_Core_Vector_next_size_91(mut size_92: usize, mut needed_93: usize, ) -> usize {
nz::int_max(nz::int_max(needed_93, nz::Num::mul(size_92, 2_usize, "std/core/vector.nz:5:66"), ), 4_usize, )
}

fn vector_reserve<T>(mut self_86: &'_ mut Vector<T>, mut more_87: usize, ) -> () {
{
let mut needed_88: usize = nz::Num::add(((*self_86).f_count), more_87, "std/core/vector.nz:33:18");
(if (*(&needed_88) <= *(&len_89((&((*self_86).f_block)), ))) { return () });
{ let a222 = Nozomi_Core_Vector_next_size_91(len_89((&((*self_86).f_block)), ), needed_88, ); resize_90((&mut ((*self_86).f_block)), a222, ) }
}
}

fn vector_pop<T>(mut self_85: &'_ mut Vector<T>, ) -> Option<T> {
{
(if vector_is_empty((&(*self_85)), ) { return <Option<T>>::None });
let by_223 = 1_usize;
match &mut ((*self_85).f_count) { place_224 => *place_224 = nz::Num::sub(*place_224, by_223, "std/core/vector.nz:39:5") };
<Option<T>>::Some({ let a225 = ((*self_85).f_count); take_21((&mut ((*self_85).f_block)), a225, ) }, )
}
}

fn slots_83<T>(mut self_84: &'_ Block<T>, ) -> *mut T {
((*self_84).f_start.as_ptr())
}

fn vector_at<'p0: 'r, 'in0: 'r, 'r, T>(mut self_81: &'p0 Vector<T>, mut i_82: usize, ) -> &'r T {
{
nz::debug_check((*(&i_82) < *(&((*self_81).f_count))), "std/core/vector.nz:45:5");
(&(*nz::ptr_place_mut(nz::ptr_add(slots_83((&((*self_81).f_block)), ), i_82, ), )))
}
}

fn vector_insert<T>(mut self_78: &'_ mut Vector<T>, mut i_79: usize, mut item_80: T, ) -> () {
{
vector_reserve((&mut (*self_78)), 1_usize, );
{
{ let a226 = i_79; let a227 = nz::Num::add(i_79, 1_usize, "std/core/vector.nz:56:26"); let a228 = nz::Num::sub(((*self_78).f_count), i_79, "std/core/vector.nz:56:34"); shift_35((&mut ((*self_78).f_block)), a226, a227, a228, ) };
write_7((&mut ((*self_78).f_block)), i_79, item_80, )
};
let by_229 = 1_usize;
match &mut ((*self_78).f_count) { place_230 => *place_230 = nz::Num::add(*place_230, by_229, "std/core/vector.nz:59:5") };

}
}

fn vector_remove<T>(mut self_75: &'_ mut Vector<T>, mut i_76: usize, ) -> T {
{
let by_231 = 1_usize;
match &mut ((*self_75).f_count) { place_232 => *place_232 = nz::Num::sub(*place_232, by_231, "std/core/vector.nz:63:5") };
{
let mut item_77: T = take_21((&mut ((*self_75).f_block)), i_76, );
{ let a233 = nz::Num::add(i_76, 1_usize, "std/core/vector.nz:69:24"); let a234 = i_76; let a235 = nz::Num::sub(((*self_75).f_count), i_76, "std/core/vector.nz:69:34"); shift_35((&mut ((*self_75).f_block)), a233, a234, a235, ) };
item_77
}
}
}

fn vector_reverse<T>(mut self_73: &'_ mut Vector<T>, ) -> () {
{
'loop_237: for item_236 in 0_usize..nz::Num::div(((*self_73).f_count), 2_usize, "std/core/vector.nz:73:17") {
let mut i_74 = item_236;
{
{ let a238 = i_74; let a239 = nz::Num::sub(nz::Num::sub(((*self_73).f_count), 1_usize, "std/core/vector.nz:75:27"), i_74, "std/core/vector.nz:75:26"); vector_swap((&mut (*self_73)), a238, a239, ) }
};
}

}
}

fn vector_swap<T>(mut self_68: &'_ mut Vector<T>, mut i_69: usize, mut j_70: usize, ) -> () {
{
{
let mut let_240 = (take_21((&mut ((*self_68).f_block)), i_69, ), take_21((&mut ((*self_68).f_block)), j_70, ), );
let (b241, b242,) = let_240;
let mut a_71 = b241;
let mut b_72 = b242;
write_7((&mut ((*self_68).f_block)), i_69, b_72, );
write_7((&mut ((*self_68).f_block)), j_70, a_71, )
}
}
}

fn vector_extend<T>(mut self_66: &'_ mut Vector<T>, mut more_67: &'_ mut Vector<T>, ) -> () {
{ let a243 = 0_usize; let a244 = (&mut (*self_66)); vector_move_end((&mut (*more_67)), a243, a244, ) }
}

fn vector_split_off<T>(mut self_63: &'_ mut Vector<T>, mut start_64: usize, ) -> Vector<T> {
{
let mut end_65: Vector<T> = vector_new();
{ let a245 = start_64; let a246 = (&mut end_65); vector_move_end((&mut (*self_63)), a245, a246, ) };
end_65
}
}

fn vector_move_end<T>(mut self_59: &'_ mut Vector<T>, mut start_60: usize, mut to_61: &'_ mut Vector<T>, ) -> () {
{
{ let a247 = nz::Num::sub(((*self_59).f_count), start_60, "std/core/vector.nz:95:16"); vector_reserve((&mut (*to_61)), a247, ) };
'loop_249: for item_248 in start_60..((*self_59).f_count) {
let mut i_62 = item_248;
{
{ let a250 = ((*to_61).f_count); let a251 = take_21((&mut ((*self_59).f_block)), i_62, ); write_7((&mut ((*to_61).f_block)), a250, a251, ) };
let by_252 = 1_usize;
match &mut ((*to_61).f_count) { place_253 => *place_253 = nz::Num::add(*place_253, by_252, "std/core/vector.nz:101:7") };

};
}
let new_254 = start_60;
((*self_59).f_count) = new_254;

}
}

fn vector_items<T>(mut self_57: &'_ mut Vector<T>, ) -> Items<T> {
{
let mut end_58: usize = ((*self_57).f_count);
let new_255 = 0_usize;
((*self_57).f_count) = new_255;
Items { f_block: { let a256 = new_4(0_usize, ); nz::replace((&mut ((*self_57).f_block)), a256, ) }, f_start: 0_usize, f_end: end_58, items: std::marker::PhantomData }
}
}

fn vector_filled<T: Clone>(mut count_53: usize, mut item_54: T, ) -> Vector<T> {
{
let mut all_55: Vector<T> = vector_with_capacity(count_53, );
'loop_258: for item_257 in 0_usize..count_53 {
let mut i_56 = item_257;
{
{ let a259 = i_56; let a260 = nz::clone((&item_54), ); write_7((&mut (all_55.f_block)), a259, a260, ) }
};
}
let new_261 = count_53;
(all_55.f_count) = new_261;
all_55
}
}

fn vector_slice<T: Clone>(mut self_48: &'_ Vector<T>, mut start_49: usize, mut end_50: usize, ) -> Vector<T> {
{
let mut part_51: Vector<T> = vector_with_capacity(nz::Num::sub(end_50, start_49, "std/core/vector.nz:124:39"), );
'loop_263: for item_262 in start_49..end_50 {
let mut i_52 = item_262;
{
{ let a264 = nz::Num::sub(i_52, start_49, "std/core/vector.nz:128:31"); let a265 = nz::clone((&(*vector_at(self_48, i_52, ))), ); write_7((&mut (part_51.f_block)), a264, a265, ) }
};
}
let new_266 = nz::Num::sub(end_50, start_49, "std/core/vector.nz:130:18");
(part_51.f_count) = new_266;
part_51
}
}

fn copy_from_43<T>(mut self_44: &'_ mut Block<T>, mut items_45: *mut T, mut target_46: usize, mut count_47: usize, ) -> () {
{
nz::debug_check((*(&nz::Num::add(target_46, count_47, "std/block.nz:47:29")) <= *(&((*self_44).f_size))), "std/block.nz:47:5");
nz::ptr_copy_from(nz::ptr_add(((*self_44).f_start.as_ptr()), target_46, ), items_45, count_47, )
}
}

fn vector_append<T: Copy>(mut self_40: &'_ mut Vector<T>, mut items_41: *mut T, mut count_42: usize, ) -> () {
{
vector_reserve((&mut (*self_40)), count_42, );
{ let a267 = items_41; let a268 = ((*self_40).f_count); let a269 = count_42; copy_from_43((&mut ((*self_40).f_block)), a267, a268, a269, ) };
let by_270 = count_42;
match &mut ((*self_40).f_count) { place_271 => *place_271 = nz::Num::add(*place_271, by_270, "std/core/vector.nz:139:5") };

}
}

fn shift_35<T>(mut self_36: &'_ mut Block<T>, mut source_37: usize, mut target_38: usize, mut count_39: usize, ) -> () {
{
nz::debug_check(((*(&nz::Num::add(source_37, count_39, "std/block.nz:42:29")) <= *(&((*self_36).f_size))) && (*(&nz::Num::add(target_38, count_39, "std/block.nz:42:60")) <= *(&((*self_36).f_size)))), "std/block.nz:42:5");
nz::ptr_copy_from(nz::ptr_add(((*self_36).f_start.as_ptr()), target_38, ), nz::ptr_add(((*self_36).f_start.as_ptr()), source_37, ), count_39, )
}
}

fn vector_append_own<T: Copy>(mut self_32: &'_ mut Vector<T>, mut count_33: usize, ) -> () {
{
let mut more_34: usize = nz::int_min(count_33, ((*self_32).f_count), );
vector_reserve((&mut (*self_32)), more_34, );
{ let a272 = 0_usize; let a273 = ((*self_32).f_count); let a274 = more_34; shift_35((&mut ((*self_32).f_block)), a272, a273, a274, ) };
let by_275 = more_34;
match &mut ((*self_32).f_count) { place_276 => *place_276 = nz::Num::add(*place_276, by_275, "std/core/vector.nz:147:5") };

}
}

fn vector_forget_items<T: Copy>(mut self_31: &'_ mut Vector<T>, ) -> () {
{
let new_277 = 0_usize;
((*self_31).f_count) = new_277;

}
}

fn vector_contains<T: PartialEq>(mut self_28: &'_ Vector<T>, mut item_29: &'_ T, ) -> bool {
{
'loop_279: for item_278 in 0_usize..((*self_28).f_count) {
let mut i_30 = item_278;
{
(if (*(&(*vector_at(self_28, i_30, ))) == *(&(*item_29))) { return true });

};
}
false
}
}

fn vector_clone<T: Clone>(mut self_27: &'_ Vector<T>, ) -> Vector<T> {
vector_slice(self_27, 0_usize, ((*self_27).f_count), )
}

fn vector_drop<T>(mut self_25: &'_ mut Vector<T>, ) -> () {
{
'loop_281: for item_280 in 0_usize..((*self_25).f_count) {
let mut i_26 = item_280;
{
drop_at_17((&mut ((*self_25).f_block)), i_26, )
};
}

}
}

fn items_next<T>(mut self_24: &'_ mut Items<T>, ) -> Option<T> {
{
(if (*(&((*self_24).f_start)) == *(&((*self_24).f_end))) { return <Option<T>>::None });
let by_282 = 1_usize;
match &mut ((*self_24).f_start) { place_283 => *place_283 = nz::Num::add(*place_283, by_282, "std/core/vector.nz:181:5") };
<Option<T>>::Some({ let a284 = nz::Num::sub(((*self_24).f_start), 1_usize, "std/core/vector.nz:183:34"); take_21((&mut ((*self_24).f_block)), a284, ) }, )
}
}

fn take_21<T>(mut self_22: &'_ mut Block<T>, mut i_23: usize, ) -> T {
{
nz::debug_check((*(&i_23) < *(&((*self_22).f_size))), "std/block.nz:17:5");
nz::ptr_read(nz::ptr_add(((*self_22).f_start.as_ptr()), i_23, ), )
}
}

fn items_next_back<T>(mut self_20: &'_ mut Items<T>, ) -> Option<T> {
{
(if (*(&((*self_20).f_start)) == *(&((*self_20).f_end))) { return <Option<T>>::None });
let by_285 = 1_usize;
match &mut ((*self_20).f_end) { place_286 => *place_286 = nz::Num::sub(*place_286, by_285, "std/core/vector.nz:187:5") };
<Option<T>>::Some({ let a287 = ((*self_20).f_end); take_21((&mut ((*self_20).f_block)), a287, ) }, )
}
}

fn drop_at_17<T>(mut self_18: &'_ mut Block<T>, mut i_19: usize, ) -> () {
{
nz::debug_check((*(&i_19) < *(&((*self_18).f_size))), "std/block.nz:22:5");
nz::ptr_drop_in_place(nz::ptr_add(((*self_18).f_start.as_ptr()), i_19, ), )
}
}

fn items_drop<T>(mut self_15: &'_ mut Items<T>, ) -> () {
{
'loop_289: for item_288 in ((*self_15).f_start)..((*self_15).f_end) {
let mut i_16 = item_288;
{
drop_at_17((&mut ((*self_15).f_block)), i_16, )
};
}

}
}

fn new_4<T>(mut size_14: usize, ) -> Block<T> {
Block { f_start: nz::start_of(nz::alloc::<T>(size_14, )), f_size: size_14, items: std::marker::PhantomData }
}

fn write_7<T>(mut self_11: &'_ mut Block<T>, mut i_12: usize, mut item_13: T, ) -> () {
{
nz::debug_check((*(&i_12) < *(&((*self_11).f_size))), "std/block.nz:12:5");
nz::ptr_write(nz::ptr_add(((*self_11).f_start.as_ptr()), i_12, ), item_13, )
}
}

fn at_8<'p0: 'r, 'in0: 'r, 'r, T>(mut self_9: &'p0 Block<T>, mut i_10: usize, ) -> &'r T {
{
nz::debug_check((*(&i_10) < *(&((*self_9).f_size))), "std/block.nz:27:5");
(&(*nz::ptr_place_mut(nz::ptr_add(((*self_9).f_start.as_ptr()), i_10, ), )))
}
}

fn items_clone<T: Clone>(mut self_3: &'_ Items<T>, ) -> Items<T> {
{
let mut rest_5: Block<T> = new_4(nz::Num::sub(((*self_3).f_end), ((*self_3).f_start), "std/core/vector.nz:199:30"), );
'loop_291: for item_290 in ((*self_3).f_start)..((*self_3).f_end) {
let mut i_6 = item_290;
{
{ let a292 = nz::Num::sub(i_6, ((*self_3).f_start), "std/core/vector.nz:203:25"); let a293 = nz::clone((&(*at_8((&((*self_3).f_block)), i_6, ))), ); write_7((&mut rest_5), a292, a293, ) }
};
}
Items { f_block: rest_5, f_start: 0_usize, f_end: nz::Num::sub(((*self_3).f_end), ((*self_3).f_start), "std/core/vector.nz:205:41"), items: std::marker::PhantomData }
}
}

mod nz {
// What the code that `nozomi build` makes needs at run time: traps, text, and
// the Rust stand-ins for the standard library, as `builtins.rs` has them for
// the interpreter. How it ends and prints is in `program.rs`, or in `library.rs`
// for a crate that Rust code uses.

use super::{Items, String, Vector};
use std::cell::Cell;
use std::cmp::Ordering;
use std::hash::{BuildHasher, Hash, RandomState};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering as Order};
use std::sync::Mutex;

// ---- traps

/// Functions that stop the program. LLVM likes to make one call of several equal
/// ones, and then a crash can't tell which of them it was. It never joins code
/// that ends in assembly, so each call has an empty piece of it at its end.
macro_rules! stops { ($($v:vis fn $f:ident($($x:ident: $t:ty),*) $body:block)*) => { $(
    #[inline(always)]
    $v fn $f($($x: $t),*) -> ! {
        #[cold]
        #[inline(never)]
        fn cold($($x: $t),*) {
            // Seen as a function that may come back, or the end would be removed.
            if std::hint::black_box(true) { $body }
        }

        cold($($x),*);

        #[cfg(all(not(miri), any(target_arch = "aarch64", target_arch = "x86_64")))]
        // SAFETY: `cold` never comes back, so nothing gets here.
        unsafe { std::arch::asm!("", options(noreturn, nomem, nostack)) }
        #[cfg(not(all(not(miri), any(target_arch = "aarch64", target_arch = "x86_64"))))]
        std::process::abort()
    }
)* } }
stops! { pub fn trap(message: &str, at: &str) { stop(message, at, "") } }
stops! {
    pub fn not_true(what: &str, sides: Option<[&dyn Show; 2]>, at: &str) {
        let mut shown = String::new();
    
        for (name, x) in ["\n  left:  ", "\n  right: "].iter().zip(sides.iter().flatten()) {
            shown.push_str(name);
            x.debug(&mut shown);
        }
    
        trap(&format!("this isn't true: `{what}`{}", &*shown), at)
    }
}

// ---- numbers

pub trait Num: Copy {
    fn add(self, o: Self, at: &str) -> Self;
    fn sub(self, o: Self, at: &str) -> Self;
    fn mul(self, o: Self, at: &str) -> Self;
    fn div(self, o: Self, at: &str) -> Self;
    fn rem(self, o: Self, at: &str) -> Self;
    fn neg(self, at: &str) -> Self;
    fn zero() -> Self;
}
pub trait Int: Num + Ord {
    fn wrap_add(self, o: Self, at: &str) -> Self;
    fn wrap_sub(self, o: Self, at: &str) -> Self;
    fn wrap_mul(self, o: Self, at: &str) -> Self;
    fn shl(self, o: Self, at: &str) -> Self;
    fn shr(self, o: Self, at: &str) -> Self;
    fn abs(self, at: &str) -> Self;
    fn pow(self, e: u32, at: &str) -> Self;
    fn narrow(n: i128) -> Option<Self>;
    fn narrow_unsigned(n: u128) -> Option<Self>;
    /// The low bits of `n`.
    fn cut(n: u128) -> Self;
    fn next(self) -> Option<Self>;
    /// How many numbers there are up to `end`, and the one after `n` of them.
    fn count_to(self, end: Self) -> u128;
    fn skip(self, n: u128) -> Self;
    /// Every number up to `end`.
    fn up_to(self, end: Self) -> impl DoubleEndedIterator<Item = Self>;
    /// Call `f` with this number and the ones after it, `count` in all.
    fn each(self, count: u128, f: impl FnMut(Self));
    const NAME: &'static str;
}
stops! {
    fn overflow(op: &str, ty: &str, at: &str) {
        let wraps = match op {
            "+" | "-" | "*" => format!("; `{op}%` wraps"),
            _ => format!(""),
        };
    
        trap(&format!("integer overflow in `{op}` on `{ty}` (it traps, always{wraps})"), at)
    }
}
macro_rules! checked { ($a:expr, $f:ident, $b:expr, $op:literal, $t:ty, $at:expr) => {
    match $a.$f($b) { Some(x) => x, None => overflow($op, stringify!($t), $at) }
} }
/// Arithmetic that can't overflow, which `ranges.rs` finds. A build with
/// `--debug` checks that. LLVM learns from it that the result is in range,
/// which plain wrapping doesn't tell it.
pub trait Fits: Sized {
    fn add(self, o: Self, at: &str) -> Self;
    fn sub(self, o: Self, at: &str) -> Self;
    fn mul(self, o: Self, at: &str) -> Self;
}
macro_rules! fits { ($a:expr, $checked:ident, $unchecked:ident, $b:expr, $at:expr) => {
    if cfg!(debug_assertions) {
        match $a.$checked($b) {
            Some(x) => x,
            None => trap("a bug in the compiler: this overflows", $at),
        }
    } else {
        // SAFETY: no two numbers that come here overflow.
        unsafe { $a.$unchecked($b) }
    }
} }
macro_rules! ints { ($($t:ident)*) => { $(
    impl Num for $t {
        #[inline(always)] fn add(self, o: Self, at: &str) -> Self { checked!(self, checked_add, o, "+", $t, at) }
        #[inline(always)] fn sub(self, o: Self, at: &str) -> Self { checked!(self, checked_sub, o, "-", $t, at) }
        #[inline(always)] fn mul(self, o: Self, at: &str) -> Self { checked!(self, checked_mul, o, "*", $t, at) }
        #[inline(always)] fn div(self, o: Self, at: &str) -> Self {
            if o == 0 { trap("division by zero", at) }
            checked!(self, checked_div, o, "/", $t, at)
        }
        #[inline(always)] fn rem(self, o: Self, at: &str) -> Self {
            if o == 0 { trap("remainder by zero", at) }
            checked!(self, checked_rem, o, "%", $t, at)
        }
        #[inline(always)] fn neg(self, at: &str) -> Self {
            match self.checked_neg() { Some(x) => x, None => overflow("-", stringify!($t), at) }
        }
        #[inline(always)] fn zero() -> Self { 0 }
    }
    impl Fits for $t {
        #[inline(always)] fn add(self, o: Self, at: &str) -> Self { fits!(self, checked_add, unchecked_add, o, at) }
        #[inline(always)] fn sub(self, o: Self, at: &str) -> Self { fits!(self, checked_sub, unchecked_sub, o, at) }
        #[inline(always)] fn mul(self, o: Self, at: &str) -> Self { fits!(self, checked_mul, unchecked_mul, o, at) }
    }
    impl Int for $t {
        #[inline(always)] fn wrap_add(self, o: Self, _: &str) -> Self { self.wrapping_add(o) }
        #[inline(always)] fn wrap_sub(self, o: Self, _: &str) -> Self { self.wrapping_sub(o) }
        #[inline(always)] fn wrap_mul(self, o: Self, _: &str) -> Self { self.wrapping_mul(o) }
        #[inline(always)] fn shl(self, o: Self, at: &str) -> Self {
            // A bit shifted out is an overflow.
            let r = u32::try_from(o).ok().and_then(|n| self.checked_shl(n).filter(|r| r >> n == self));
            match r { Some(x) => x, None => overflow("<<", stringify!($t), at) }
        }
        #[inline(always)] fn shr(self, o: Self, at: &str) -> Self {
            match u32::try_from(o).ok().and_then(|n| self.checked_shr(n)) { Some(x) => x, None => overflow(">>", stringify!($t), at) }
        }
        fn abs(self, at: &str) -> Self { if self < Self::zero() { Num::neg(self, at) } else { self } }
        fn pow(self, e: u32, at: &str) -> Self {
            match self.checked_pow(e) { Some(x) => x, None => trap("integer overflow in `pow`", at) }
        }
        fn narrow(n: i128) -> Option<Self> { n.try_into().ok() }
        fn narrow_unsigned(n: u128) -> Option<Self> { n.try_into().ok() }
        fn cut(n: u128) -> Self { n as $t }
        fn next(self) -> Option<Self> { self.checked_add(1) }
        fn count_to(self, end: Self) -> u128 { if self < end { (end as u128).wrapping_sub(self as u128) } else { 0 } }
        fn skip(self, n: u128) -> Self { self.wrapping_add(n as $t) }
        fn up_to(self, end: Self) -> impl DoubleEndedIterator<Item = Self> { self..end }
        #[inline(always)] fn each(self, count: u128, mut f: impl FnMut(Self)) {
            if count > 0 {
                // The last one apart: the one after it may not fit the type.
                let last = self.skip(count - 1);
                for n in self..last { f(n) }
                f(last)
            }
        }
        const NAME: &'static str = stringify!($t);
    }
    impl Show for $t {
        #[inline]
        fn debug(&self, out: &mut String) {
            use std::fmt::Write;
            let Ok(n) = u64::try_from(self.abs_diff(0)) else { return write!(out, "{self}").unwrap() };
            if *self < 0 { out.push_str("-") }
            decimal(out, n)
        }
        fn compound(&self) -> bool { *self < 0 }
    }
)* } }
macro_rules! floats { ($($t:ident)*) => { $(
    impl Num for $t {
        #[inline(always)] fn add(self, o: Self, _: &str) -> Self { self + o }
        #[inline(always)] fn sub(self, o: Self, _: &str) -> Self { self - o }
        #[inline(always)] fn mul(self, o: Self, _: &str) -> Self { self * o }
        #[inline(always)] fn div(self, o: Self, _: &str) -> Self { self / o }
        #[inline(always)] fn rem(self, o: Self, _: &str) -> Self { self % o }
        #[inline(always)] fn neg(self, _: &str) -> Self { -self }
        #[inline(always)] fn zero() -> Self { 0.0 }
    }
    impl Show for $t {
        fn debug(&self, out: &mut String) {
            use std::fmt::Write;
            if self.is_finite() && self.fract() == 0.0 && self.abs() < 1e15 { write!(out, "{self:.1}") } else { write!(out, "{self}") }.unwrap()
        }
        fn compound(&self) -> bool { *self < 0.0 }
    }
)* } }
ints!(i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 usize isize);
floats!(f32 f64);

/// Anything `u32.from` or `f64.from` takes.
pub trait Number: Copy {
    fn to_int<T: Int>(self) -> Option<T>;
    fn truncate<T: Int>(self) -> Option<T> { self.to_int() }
    fn to_f32(self) -> f32;
    fn to_f64(self) -> f64;
    fn text(self) -> std::string::String;
}
macro_rules! numbers { ($($t:ident)*) => { $(
    impl Number for $t {
        fn truncate<T: Int>(self) -> Option<T> { Some(T::cut(self as u128)) }
        fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
        fn to_f32(self) -> f32 { self as f32 }
        fn to_f64(self) -> f64 { self as f64 }
        fn text(self) -> std::string::String { self.to_string() }
    }
)* } }
numbers!(i8 i16 i32 i64 i128 u8 u16 u32 u64 usize isize);
macro_rules! float_numbers { ($($t:ident)*) => { $(
    impl Number for $t {
        fn to_int<T: Int>(self) -> Option<T> { self.truncate() }
        fn truncate<T: Int>(self) -> Option<T> {
            let n = self.trunc() as f64;
            if n >= 0.0 && n < u128::MAX as f64 { T::narrow_unsigned(n as u128) }
            else if n < 0.0 && n >= i128::MIN as f64 { T::narrow(n as i128) }
            else { None }
        }
        fn to_f32(self) -> f32 { self as f32 }
        fn to_f64(self) -> f64 { self as f64 }
        fn text(self) -> std::string::String { self.to_string() }
    }
)* } }
float_numbers!(f32 f64);
impl Number for u128 {
    fn truncate<T: Int>(self) -> Option<T> { Some(T::cut(self)) }
    fn to_int<T: Int>(self) -> Option<T> { T::narrow_unsigned(self) }
    fn to_f32(self) -> f32 { self as f32 }
    fn to_f64(self) -> f64 { self as f64 }
    fn text(self) -> std::string::String { self.to_string() }
}
impl Number for char {
    fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
    fn to_f32(self) -> f32 { self as u32 as f32 }
    fn to_f64(self) -> f64 { self as u32 as f64 }
    fn text(self) -> std::string::String { (self as u32).to_string() }
}
impl Number for bool {
    fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
    fn to_f32(self) -> f32 { self as u8 as f32 }
    fn to_f64(self) -> f64 { self as u8 as f64 }
    fn text(self) -> std::string::String { (self as u8).to_string() }
}
#[inline(always)]
pub fn int_from<T: Int>(x: impl Number, at: &str) -> T {
    match x.to_int() {
        Some(x) => x,
        None => misfit(x, T::NAME, at),
    }
}
#[inline(always)]
pub fn int_truncate_from<T: Int>(x: impl Number, at: &str) -> T {
    match x.truncate() { Some(x) => x, None => trap(&format!("{} doesn't fit in {}", x.text(), T::NAME), at) }
}
pub fn int_try_from<T: Int>(x: impl Number) -> Result<T, String> {
    x.to_int().ok_or_else(|| format!("{} doesn't fit in {}", x.text(), T::NAME).into())
}
stops! {
    fn misfit(x: impl Number, name: &str, at: &str) {
        trap(&format!("{} doesn't fit in {name}: use `{name}.try_from`", x.text()), at)
    }
}
stops! { fn not_a_char(x: impl Number, at: &str) { trap(&format!("{} is not a character", x.text()), at) } }
#[inline(always)]
fn to_char(x: impl Number) -> Option<char> { x.to_int().and_then(char::from_u32) }
#[inline(always)]
pub fn char_from(x: impl Number, at: &str) -> char {
    match to_char(x) { Some(c) => c, None => not_a_char(x, at) }
}
pub fn char_try_from(x: impl Number) -> Result<char, String> {
    to_char(x).ok_or_else(|| format!("{} is not a character", x.text()).into())
}
pub fn int_abs<T: Int>(x: T, at: &str) -> T { x.abs(at) }
pub fn int_pow<T: Int>(x: T, e: u32, at: &str) -> T { x.pow(e, at) }
pub fn int_min<T: Ord>(a: T, b: T) -> T { a.min(b) }
pub fn int_max<T: Ord>(a: T, b: T) -> T { a.max(b) }
macro_rules! float_fns { ($($name:ident $f:ident)*) => { $(pub fn $name<T: Float>(x: T) -> T { T::of(x.f64().$f()) })* } }
pub trait Float: Copy { fn f64(self) -> f64; fn of(x: f64) -> Self; }
impl Float for f64 { fn f64(self) -> f64 { self } fn of(x: f64) -> f64 { x } }
impl Float for f32 { fn f64(self) -> f64 { self as f64 } fn of(x: f64) -> f32 { x as f32 } }
float_fns!(float_sqrt sqrt float_abs abs float_floor floor float_ceil ceil float_round round);
pub fn float_min<T: Float>(a: T, b: T) -> T { T::of(a.f64().min(b.f64())) }
pub fn float_max<T: Float>(a: T, b: T) -> T { T::of(a.f64().max(b.f64())) }
pub fn float_ieee_eq<T: Float>(a: T, b: T) -> bool { a.f64() == b.f64() }
pub fn float_total_cmp<T: Float>(a: T, b: T) -> i32 { a.f64().total_cmp(&b.f64()) as i32 }
#[inline(always)]
pub fn order<T: PartialOrd>(a: T, b: T, at: &str) -> Ordering {
    match a.partial_cmp(&b) {
        Some(o) => o,
        None => trap("a NaN can't be ordered: use `total_cmp`", at),
    }
}

pub fn cmp<T: PartialOrd + ?Sized>(a: &T, b: &T) -> i32 { a.partial_cmp(b).map_or(0, |o| o as i32) }

#[derive(Clone, Copy)]
pub struct Range<T> { pub start: T, pub end: T }
impl<T: Int> Range<T> {
    pub fn new(start: T, end: T, inclusive: bool, at: &str) -> Self {
        let end = match if inclusive { end.next() } else { Some(end) } {
            Some(end) => end,
            None => trap("this range ends past the largest value of its type", at),
        };

        Range { start, end }
    }
    pub fn iter(self) -> impl DoubleEndedIterator<Item = T> {
        self.start.up_to(self.end)
    }
}

// ---- text

/// The text of a value: `display` for `#{x}`, `debug` for `#{x:?}`.
pub trait Show {
    fn debug(&self, out: &mut String);
    fn display(&self, out: &mut String) { self.debug(out) }
    /// Needs parentheses inside a variant: `Some (Some 1)`.
    fn compound(&self) -> bool { false }
}
/// A value from Rust, to be shown. An `Rc<T>` has a text if its `T` has one:
/// Rust picks `RustDisplay` and `RustDebug` where they hold, and `RustName`
/// everywhere else, because that needs one more borrow.
pub struct Rusty<'a, T: ?Sized>(pub &'a T);
pub trait RustDisplay {
    fn displayed(&self, name: &str, out: &mut String);
}
impl<T: std::fmt::Display + ?Sized> RustDisplay for Rusty<'_, T> {
    fn displayed(&self, _: &str, out: &mut String) { out.push_str(&format!("{}", self.0)) }
}
pub trait RustDebug {
    fn debugged(&self, name: &str, out: &mut String);
}
impl<T: std::fmt::Debug + ?Sized> RustDebug for Rusty<'_, T> {
    fn debugged(&self, _: &str, out: &mut String) { out.push_str(&format!("{:?}", self.0)) }
}
pub trait RustName {
    fn displayed(&self, name: &str, out: &mut String) { out.push_str(name) }
    fn debugged(&self, name: &str, out: &mut String) { out.push_str(name) }
}
impl<T: ?Sized> RustName for &Rusty<'_, T> {}
pub fn payload(x: &impl Show, out: &mut String) {
    out.push(' ');

    if x.compound() {
        out.push('(');
        x.debug(out);
        out.push(')');
    } else {
        x.debug(out);
    }
}
impl<T: Show + ?Sized> Show for &T {
    fn debug(&self, out: &mut String) { (**self).debug(out) }
    fn display(&self, out: &mut String) { (**self).display(out) }
    fn compound(&self) -> bool { (**self).compound() }
}
impl<T: Show + ?Sized> Show for &mut T {
    fn debug(&self, out: &mut String) { (**self).debug(out) }
    fn display(&self, out: &mut String) { (**self).display(out) }
    fn compound(&self) -> bool { (**self).compound() }
}
pub struct Stored<F: ?Sized>(pub Box<F>);
impl<F: ?Sized> std::ops::Deref for Stored<F> {
    type Target = F;
    fn deref(&self) -> &F { &self.0 }
}
impl<F: ?Sized> std::ops::DerefMut for Stored<F> {
    fn deref_mut(&mut self) -> &mut F { &mut self.0 }
}
impl<F: ?Sized> Show for Stored<F> {
    fn debug(&self, out: &mut String) { out.push_str("<function>") }
}
impl<T: Show + ?Sized> Show for Box<T> {
    fn debug(&self, out: &mut String) { (**self).debug(out) }
    fn display(&self, out: &mut String) { (**self).display(out) }
    fn compound(&self) -> bool { (**self).compound() }
}
impl Show for () { fn debug(&self, out: &mut String) { out.push_str("()") } }
impl Show for bool { fn debug(&self, out: &mut String) { out.push_str(if *self { "true" } else { "false" }) } }
impl Show for char {
    fn debug(&self, out: &mut String) { out.push_str(&format!("{self:?}")) }
    fn display(&self, out: &mut String) { out.push(*self) }
}
impl Show for String {
    fn debug(&self, out: &mut String) { out.push_str(&format!("{:?}", &**self)) }
    fn display(&self, out: &mut String) { super::string_push_str(out, self) }
}
fn list<T: Show>(items: impl Iterator<Item = T>, out: &mut String) {
    for (i, x) in items.enumerate() {
        if i > 0 { out.push_str(", ") }
        x.debug(out);
    }
}
impl<T: Show> Show for Vector<T> {
    fn debug(&self, out: &mut String) { out.push('['); list(self.iter(), out); out.push(']') }
}
/// What `{:?}` shows of a `Map`.
pub fn show_map<'a, K: Show + 'a, V: Show + 'a>(entries: impl Iterator<Item = (&'a K, &'a V)>, out: &mut String) {
    out.push('{');

    for (i, (k, v)) in entries.enumerate() {
        if i > 0 { out.push_str(", ") }
        k.debug(out);
        out.push_str(": ");
        v.debug(out);
    }

    out.push('}')
}
impl<T: AtomicValue + Show> Show for Atomic<T> {
    fn debug(&self, out: &mut String) { out.push_str("Atomic"); payload(&T::load(&self.0, Order::Relaxed), out) }
    fn compound(&self) -> bool { true }
}
impl<T: Show> Show for Range<T> {
    fn debug(&self, out: &mut String) { self.start.debug(out); out.push_str(".."); self.end.debug(out) }
}
impl<T: Show> Show for Option<T> {
    fn debug(&self, out: &mut String) {
        match self { Some(x) => { out.push_str("Some"); payload(x, out) } None => out.push_str("None") }
    }
    fn compound(&self) -> bool { self.is_some() }
}
impl<T: Show, E: Show> Show for Result<T, E> {
    fn debug(&self, out: &mut String) {
        match self { Ok(x) => { out.push_str("Ok"); payload(x, out) } Err(x) => { out.push_str("Err"); payload(x, out) } }
    }
    fn compound(&self) -> bool { true }
}
macro_rules! tuples { ($(($($t:ident $i:tt)*))*) => { $(impl<$($t: Show),*> Show for ($($t,)*) {
    fn debug(&self, out: &mut String) {
        out.push('(');
        $( if $i > 0 { out.push_str(", ") } self.$i.debug(out); )*
        out.push(')')
    }
})* } }
tuples!(
    (A 0)
    (A 0 B 1)
    (A 0 B 1 C 2)
    (A 0 B 1 C 2 D 3)
    (A 0 B 1 C 2 D 3 E 4)
    (A 0 B 1 C 2 D 3 E 4 F 5)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9 K 10)
    (A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7 I 8 J 9 K 10 L 11)
);

pub fn pad(out: &mut String, align: char, width: usize, body: impl FnOnce(&mut String)) {
    let mut s = String::new();
    body(&mut s);
    let gap = width.saturating_sub(s.chars().count());

    if align == '0' {
        let sign = s.starts_with("-") as usize;
        out.push_str(&s[..sign]);
        (0..gap).for_each(|_| out.push('0'));
        out.push_str(&s[sign..]);
        return;
    }

    let left = match align { '<' => 0, '>' => gap, _ => gap / 2 };
    (0..left).for_each(|_| out.push(' '));
    out.push_str(&s);
    (left..gap).for_each(|_| out.push(' '));
}

#[derive(Clone, PartialEq, Eq)]
pub struct Error(String);
impl Show for Error {
    fn debug(&self, out: &mut String) { self.0.debug(out) }
    fn display(&self, out: &mut String) { out.push_str(&self.0) }
}
pub fn error_new(text: String) -> Error { Error(text) }

// ---- Map: loops over `std/core/entries.nz`

/// The places of the entries, without the gaps.
pub fn places(end: usize, gaps: usize, gone: &[u64]) -> impl Iterator<Item = usize> + '_ {
    (0..end).filter(move |i| gaps == 0 || gone.get(i / 64).is_none_or(|bits| bits >> (i % 64) & 1 == 0))
}
/// Moves the entries out. The memory from `start` on is no longer the caller's.
pub unsafe fn together<T>(start: *mut T, size: usize, end: usize, gaps: usize, gone: Vector<u64>) -> Items<T> {
    let mut items: Vector<T> = Vector::default();
    (items.f_block.f_start, items.f_block.f_size) = (start_of(start), size);

    for i in places(end, gaps, &gone) {
        // SAFETY: the entry is there, and it stays or moves into a gap.
        unsafe { start.add(items.f_count).copy_from(start.add(i), 1) }
        items.f_count += 1;
    }

    items.into_iter()
}
/// The entries of a Map that has borrows in it, as `Borrows` is for a Vector:
/// `T` has a destructor of its own, which only drops the items `I`. So this
/// drops it as `E`, where the borrows last forever, and the markers keep what
/// `I` itself needs then and how long the borrows in `T` last.
pub struct Kept<T, E, I>(E, std::marker::PhantomData<(fn() -> T, I)>);
impl<T, E, I> From<T> for Kept<T, E, I> {
    // SAFETY: the types only differ in how long their borrows last.
    #[inline(always)]
    fn from(x: T) -> Self { Kept(unsafe { same(x) }, std::marker::PhantomData) }
}
impl<T, E, I> std::ops::Deref for Kept<T, E, I> {
    type Target = T;
    // SAFETY: as in `from`.
    #[inline(always)]
    fn deref(&self) -> &T { unsafe { &*std::ptr::from_ref(&self.0).cast() } }
}
impl<T, E, I> std::ops::DerefMut for Kept<T, E, I> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut T { unsafe { &mut *std::ptr::from_mut(&mut self.0).cast() } }
}
impl<T: Clone, E, I> Clone for Kept<T, E, I> { fn clone(&self) -> Self { T::clone(self).into() } }
impl<T: Show, E, I> Show for Kept<T, E, I> { fn debug(&self, out: &mut String) { T::debug(self, out) } }

// ---- Vector: what Rust needs to know about `std/core/vector.nz`

impl<T> std::ops::Deref for Vector<T> {
    type Target = [T];
    #[inline(always)]
    fn deref(&self) -> &[T] { unsafe { std::slice::from_raw_parts(self.f_block.f_start.as_ptr(), self.f_count) } }
}
impl<T> std::ops::DerefMut for Vector<T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [T] { unsafe { std::slice::from_raw_parts_mut(self.f_block.f_start.as_ptr(), self.f_count) } }
}
/// It owns its items, so it is as safe to send and to share as they are.
unsafe impl<T: Send> Send for Vector<T> {}
unsafe impl<T: Sync> Sync for Vector<T> {}

impl<T: PartialEq> PartialEq for Vector<T> { fn eq(&self, o: &Self) -> bool { **self == **o } }
impl<T: Eq> Eq for Vector<T> {}
impl<T: PartialOrd> PartialOrd for Vector<T> { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { (**self).partial_cmp(&**o) } }
impl<T: Ord> Ord for Vector<T> { fn cmp(&self, o: &Self) -> Ordering { (**self).cmp(&**o) } }
impl<T: Hash> Hash for Vector<T> { fn hash<H: std::hash::Hasher>(&self, h: &mut H) { (**self).hash(h) } }
impl<T> Default for Vector<T> { fn default() -> Self { super::vector_new() } }

/// The Vector a literal makes.
pub fn vector<T, const N: usize>(items: [T; N]) -> Vector<T> {
    let mut v: Vector<T> = super::vector_with_capacity(N);
    unsafe { v.f_block.f_start.cast::<[T; N]>().write(items) }
    v.f_count = N;
    v
}
impl<T> FromIterator<T> for Vector<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let mut items = items.into_iter();
        let known = items.size_hint().0;
        let mut v: Vector<T> = super::vector_with_capacity(known);
        // There is room for the ones that were announced, so they need no check.
        let (start, mut count) = (v.f_block.f_start.as_ptr(), 0);
        items.by_ref().take(known).for_each(|x| {
            unsafe { start.add(count).write(x) }
            count += 1;
        });
        v.f_count = count;
        items.for_each(|x| super::vector_push(&mut v, x));
        v
    }
}
impl<T> IntoIterator for Vector<T> {
    type Item = T;
    type IntoIter = Items<T>;
    fn into_iter(mut self) -> Items<T> { super::vector_items(&mut self) }
}
impl<T> Iterator for Items<T> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> { super::items_next(self) }
    fn size_hint(&self) -> (usize, Option<usize>) { let n = self.f_end - self.f_start; (n, Some(n)) }
}
impl<T> DoubleEndedIterator for Items<T> {
    #[inline]
    fn next_back(&mut self) -> Option<T> { super::items_next_back(self) }
}

/// A Vector whose items have borrows in them. Dropping it doesn't use them, so
/// what they borrow from may already be gone, as with Rust's own `Vec`. Rust
/// only allows that where the destructor's type has no such borrow. So this
/// owns a Vector of `E`, which is `T` as if every borrow in it lasted forever,
/// and only `Deref` lends it, as the Vector of `T` that it is. The marker keeps
/// what `T` itself needs when it is dropped.
#[repr(transparent)]
pub(super) struct Borrows<T, E>(Vector<E>, std::marker::PhantomData<T>);
/// What is left of one that a loop takes apart.
pub(super) struct BorrowsLeft<T, E>(Items<E>, std::marker::PhantomData<T>);

/// The compiler writes the `E` that belongs to `T`.
#[inline(always)]
pub(super) fn borrows<T, E>(items: impl Into<Vector<T>>) -> Borrows<T, E> {
    // SAFETY: the types only differ in how long their borrows last.
    Borrows(unsafe { same(items.into()) }, std::marker::PhantomData)
}
#[inline(always)]
pub(super) fn lent_borrows<T, E>(items: &Vector<T>) -> &Borrows<T, E> {
    // SAFETY: as in `borrows`, and it is nothing but a Vector.
    unsafe { &*std::ptr::from_ref(items).cast() }
}
/// The same value as another type.
#[inline(always)]
unsafe fn same<A, B>(x: A) -> B {
    let x = std::mem::ManuallyDrop::new(x);
    unsafe { std::ptr::from_ref(&x).cast::<B>().read() }
}
impl<T, E> std::ops::Deref for Borrows<T, E> {
    type Target = Vector<T>;
    #[inline(always)]
    fn deref(&self) -> &Vector<T> { unsafe { &*std::ptr::from_ref(self).cast() } }
}
impl<T, E> std::ops::DerefMut for Borrows<T, E> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut Vector<T> { unsafe { &mut *std::ptr::from_mut(self).cast() } }
}
impl<T, E> From<Borrows<T, E>> for Vector<T> {
    #[inline(always)]
    fn from(items: Borrows<T, E>) -> Self { unsafe { same(items.0) } }
}
impl<T, E> IntoIterator for Borrows<T, E> {
    type Item = T;
    type IntoIter = BorrowsLeft<T, E>;
    fn into_iter(self) -> Self::IntoIter { BorrowsLeft(self.0.into_iter(), self.1) }
}
impl<T, E> Iterator for BorrowsLeft<T, E> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> { self.0.next().map(|x| unsafe { same(x) }) }
    fn size_hint(&self) -> (usize, Option<usize>) { self.0.size_hint() }
}
impl<T, E> DoubleEndedIterator for BorrowsLeft<T, E> {
    #[inline]
    fn next_back(&mut self) -> Option<T> { self.0.next_back().map(|x| unsafe { same(x) }) }
}
impl<T, E> FromIterator<T> for Borrows<T, E> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self { borrows(items.into_iter().collect::<Vector<T>>()) }
}
impl<T, E> Default for Borrows<T, E> { fn default() -> Self { borrows(Vector::default()) } }
impl<T: Clone, E> Clone for Borrows<T, E> { fn clone(&self) -> Self { borrows((**self).clone()) } }
impl<T: PartialEq, E> PartialEq for Borrows<T, E> { fn eq(&self, o: &Self) -> bool { **self == **o } }
impl<T: Eq, E> Eq for Borrows<T, E> {}
impl<T: PartialOrd, E> PartialOrd for Borrows<T, E> { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { (**self).partial_cmp(&**o) } }
impl<T: Ord, E> Ord for Borrows<T, E> { fn cmp(&self, o: &Self) -> Ordering { (**self).cmp(&**o) } }
impl<T: Hash, E> Hash for Borrows<T, E> { fn hash<H: std::hash::Hasher>(&self, h: &mut H) { (**self).hash(h) } }
impl<T: Show, E> Show for Borrows<T, E> { fn debug(&self, out: &mut String) { (**self).debug(out) } }

// ---- String: what Rust needs to know about `std/core/string.nz`

impl std::ops::Deref for String {
    type Target = str;
    #[inline(always)]
    fn deref(&self) -> &str { unsafe { std::str::from_utf8_unchecked(&self.f_utf8) } }
}
impl Default for String { fn default() -> Self { String::new() } }
/// `Folded` counts the length in, so nothing has to mark the end.
impl Hash for String { fn hash<H: std::hash::Hasher>(&self, h: &mut H) { h.write(self.as_bytes()) } }

/// A String that points at text it doesn't own. It has no room, so it
/// never writes to the text or frees it.
#[inline(always)]
pub const fn text(text: &str) -> String { with_room(text.as_ptr().cast_mut(), text.len(), 0) }
/// The text of a literal that the program only borrows.
pub struct Literal(pub String);
// SAFETY: nothing changes it.
unsafe impl Sync for Literal {}
pub const fn literal(text: &'static str) -> Literal { Literal(self::text(text)) }
/// Takes over the memory of Rust's String. That of its Vec is all of it, and that of its
/// `str` is only what is in use.
impl From<std::string::String> for String {
    fn from(text: std::string::String) -> Self { String { f_utf8: vector_from(text.into_bytes()) } }
}
#[inline(always)]
const fn with_room(start: *mut u8, len: usize, room: usize) -> String {
    use std::marker::PhantomData as P;
    let block = super::Block { f_start: start_of(start), f_size: room, items: P };
    String { f_utf8: Vector { f_block: block, f_count: len, items: P } }
}

/// The parts of a String for a loop, which come one at a time and stay where
/// they are.
pub fn string_each_char(text: &String) -> impl DoubleEndedIterator<Item = char> + '_ { text.as_str().chars() }
pub fn string_each_word(text: &String) -> impl Iterator<Item = Lent<'_, String>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (start, end) = super::string_next_word(text, at)?;
        at = end;
        Some(part(text, start, end))
    })
}
pub fn string_each_line(text: &String) -> impl Iterator<Item = Lent<'_, String>> {
    let mut start = 0;
    std::iter::from_fn(move || {
        let (end, after) = super::string_next_line(text, start, &self::text("\n"))?;
        Some(part(text, std::mem::replace(&mut start, after), end))
    })
}
pub fn string_each_part<'a>(text: &'a String, separator: &String) -> impl Iterator<Item = Lent<'a, String>> {
    // Empty text is around every character, so the next one is after it.
    let (mut start, mut from) = (0, Some(0));
    std::iter::from_fn(move || {
        let found = super::string_find_from(text, from?, separator);
        let end = found.unwrap_or(text.len());
        let part = part(text, start, end);
        start = end + separator.len();
        let skipped = if !separator.is_empty() { 0 } else { text.as_str()[end..].chars().next().map_or(1, char::len_utf8) };
        from = found.map(|_| start + skipped);
        Some(part)
    })
}
/// What `index_text` of the library found, or the index and the length.
pub type Found<'a> = Result<(&'a String, usize, usize), (usize, usize)>;
#[inline(always)]
pub fn string_part<'a>(found: Found<'a>, at: &str) -> Lent<'a, String> {
    let (text, start, end) = found.unwrap_or_else(|(i, len)| out_of_bounds(i, len, at));
    lend_text(&text.as_str()[start..end])
}
fn part(text: &String, start: usize, end: usize) -> Lent<'_, String> {
    // SAFETY: both are where a character starts, or the end.
    lend_text(unsafe { text.as_str().get_unchecked(start..end) })
}

/// The digits of 0 to 99.
static PAIRS: [[u8; 2]; 100] = {
    let mut pairs = [[0; 2]; 100];
    let mut n = 0;

    while n < 100 {
        pairs[n] = [b'0' + n as u8 / 10, b'0' + n as u8 % 10];
        n += 1;
    }

    pairs
};

/// Adds the digits of a number, two at a time and right where they belong.
#[inline]
fn decimal(out: &mut String, mut n: u64) {
    let size = n.checked_ilog10().unwrap_or(0) as usize + 1;
    let start = out.len();

    if start + size > super::vector_capacity(&out.f_utf8) {
        super::string_grow(out, size);
    }

    // SAFETY: there is room for this many bytes after the text.
    let digits = unsafe {
        let place = out.f_utf8.f_block.f_start.as_ptr().add(start);
        std::slice::from_raw_parts_mut(place.cast::<std::mem::MaybeUninit<u8>>(), size)
    };
    let mut pairs = digits.rchunks_exact_mut(2);

    for pair in &mut pairs {
        pair.write_copy_of_slice(&PAIRS[(n % 100) as usize]);
        n /= 100;
    }

    if let [first] = pairs.into_remainder() {
        first.write(b'0' + n as u8);
    }

    out.f_utf8.f_count = start + size;
}

/// So that the text of a value can be written as Rust's own is.
impl String {
    pub fn new() -> Self { text("") }
    pub fn as_str(&self) -> &str { self }
    #[inline]
    pub fn push_str(&mut self, more: &str) { super::string_push_str(self, &text(more)) }
    pub fn push(&mut self, c: char) { super::string_push(self, c) }
}
impl std::fmt::Write for String {
    fn write_str(&mut self, more: &str) -> std::fmt::Result { Ok(self.push_str(more)) }
}

// ---- values that go to Rust crates and come back

/// Says what type `x` has.
pub fn typed<T>(x: T) -> T { x }
/// A String or a Vector around something that Rust owns, for a program that
/// only borrows it. It is behind a `&`, so nothing changes or frees it.
pub struct Lent<'a, T>(std::mem::ManuallyDrop<T>, std::marker::PhantomData<&'a T>);
impl<T> std::ops::Deref for Lent<'_, T> {
    type Target = T;
    #[inline(always)]
    fn deref(&self) -> &T { &self.0 }
}
impl std::borrow::Borrow<String> for Lent<'_, String> { fn borrow(&self) -> &String { self } }
#[inline(always)]
pub fn lend_text(x: &str) -> Lent<'_, String> { Lent(std::mem::ManuallyDrop::new(text(x)), std::marker::PhantomData) }
#[inline(always)]
pub fn lend_list<T>(x: &[T]) -> Lent<'_, Vector<T>> {
    use std::marker::PhantomData as P;
    let block = super::Block { f_start: start_of(x.as_ptr().cast_mut()), f_size: x.len(), items: P };
    Lent(std::mem::ManuallyDrop::new(Vector { f_block: block, f_count: x.len(), items: P }), P)
}
// Rust and Nozomi get memory from the same place and describe it to it the
// same way, so text and lists change hands without a copy.
pub fn text_from(text: std::string::String) -> String { text.into() }
pub fn rust_text(text: String) -> std::string::String {
    // The bytes of a literal belong to the program.
    if text.f_utf8.f_block.f_size == 0 { return std::string::String::from(&*text) }
    let mut text = text;
    // SAFETY: a Nozomi String is UTF-8.
    unsafe { std::string::String::from_utf8_unchecked(rust_vec(std::mem::take(&mut text.f_utf8))) }
}
pub fn vector_from<T>(items: Vec<T>) -> Vector<T> {
    use std::marker::PhantomData as P;
    let mut items = std::mem::ManuallyDrop::new(items);
    let block = super::Block { f_start: start_of(items.as_mut_ptr()), f_size: items.capacity(), items: P };
    Vector { f_block: block, f_count: items.len(), items: P }
}
pub fn rust_vec<T>(items: impl Into<Vector<T>>) -> Vec<T> {
    let items = std::mem::ManuallyDrop::new(items.into());
    // SAFETY: the memory is from the same allocator, with this many slots.
    unsafe { Vec::from_raw_parts(items.f_block.f_start.as_ptr(), items.f_count, items.f_block.f_size) }
}
/// Text or a list that was taken out of a Rust value to change it. It goes
/// back however the change ends, also with a `return`.
pub struct PutBack<'a, T, R, F: FnMut(T) -> R> { value: Option<T>, place: &'a mut R, back: F }
impl<'a, T, R, F: FnMut(T) -> R> PutBack<'a, T, R, F> {
    pub fn new(value: T, place: &'a mut R, back: F) -> Self { PutBack { value: Some(value), place, back } }
    pub fn value(&mut self) -> &mut T {
        match &mut self.value {
            Some(x) => x,
            None => trap("a bug in the compiler: this value is gone", ""),
        }
    }
}
impl<T, R, F: FnMut(T) -> R> Drop for PutBack<'_, T, R, F> {
    fn drop(&mut self) {
        if let Some(x) = self.value.take() { *self.place = (self.back)(x); }
    }
}
pub fn rust_array<T, const N: usize>(items: Vec<T>) -> [T; N] {
    let count = items.len();
    items.try_into().unwrap_or_else(|_| trap(&format!("this Rust function takes {N} items, not {count}"), ""))
}
/// An item of a list inside a Rust value.
pub fn rust_at_mut<'a, T>(v: &'a mut [T], i: usize, at: &str) -> &'a mut T { let i = index(i, v.len(), at); &mut v[i] }
pub fn rust_range<T>(r: Range<T>) -> std::ops::Range<T> { r.start..r.end }
pub fn range_from<T>(r: std::ops::Range<T>) -> Range<T> { Range { start: r.start, end: r.end } }
pub fn rust_error(e: Error) -> Box<dyn std::error::Error + Send + Sync> { rust_text(e.0).into() }

// ---- standard library stand-ins

pub fn clone<T: Clone>(x: &T) -> T { x.clone() }
pub fn drop<T>(_: T) {}

pub fn string_from_utf8(bytes: &Vector<u8>) -> Option<String> {
    std::str::from_utf8(bytes).ok().map(|text| text.to_string().into())
}
pub fn string_lower(s: &String) -> String { s.to_lowercase().into() }
pub fn string_upper(s: &String) -> String { s.to_uppercase().into() }
#[inline]
pub fn string_parse<T: std::str::FromStr>(s: &String) -> Result<T, String> {
    // Looking for spaces takes longer than reading the number, so only when an
    // end isn't a visible ASCII character.
    let may_be_space = |end: Option<&u8>| end.is_some_and(|b| !b.is_ascii_graphic());
    let bytes = s.as_bytes();
    let number = if may_be_space(bytes.first()) || may_be_space(bytes.last()) { s.trim() } else { s };
    number.parse().map_err(|_| not_a_number(s))
}
#[cold]
fn not_a_number(s: &str) -> String { format!("`{s}` is not a number").into() }

pub fn char_is_digit(c: char) -> bool { c.is_ascii_digit() }
pub fn char_is_alphabetic(c: char) -> bool { c.is_alphabetic() }
pub fn char_is_alphanumeric(c: char) -> bool { c.is_alphanumeric() }
pub fn char_is_whitespace(c: char) -> bool { c.is_whitespace() }
pub fn char_is_uppercase(c: char) -> bool { c.is_uppercase() }
pub fn char_is_lowercase(c: char) -> bool { c.is_lowercase() }
pub fn char_to_digit(c: char) -> Option<u32> { c.to_digit(10) }
pub fn char_lower(c: char) -> char { only(c.to_lowercase()).unwrap_or(c) }
pub fn char_upper(c: char) -> char { only(c.to_uppercase()).unwrap_or(c) }
/// `ß` in upper case is two characters, which isn't a `char`.
fn only(mut chars: impl Iterator<Item = char>) -> Option<char> { chars.next().filter(|_| chars.next().is_none()) }

#[inline(always)]
pub fn index(i: usize, len: usize, at: &str) -> usize {
    if i >= len { out_of_bounds(i, len, at) }
    i
}
stops! {
    fn out_of_bounds(i: usize, len: usize, at: &str) {
        trap(&format!("index {i} is out of bounds for length {len}"), at)
    }
}
#[inline(always)]
pub unsafe fn item<'a, C, K, T>(c: &'a C, k: K, place: impl Fn(&C, K) -> *mut T, at: &str) -> &'a T {
    // SAFETY: the library gives null or a slot that stays live while `c` is borrowed.
    unsafe { place(c, k).as_ref() }.unwrap_or_else(|| no_item(at))
}
#[inline(always)]
pub unsafe fn item_mut<'a, C, K, T>(c: &'a mut C, k: K, place: impl Fn(&C, K) -> *mut T, at: &str) -> &'a mut T {
    // SAFETY: as above, with exclusive access to the collection.
    unsafe { place(c, k).as_mut() }.unwrap_or_else(|| no_item(at))
}
stops! { fn no_item(at: &str) { trap("this pool has no item with this id", at) } }
#[inline(always)]
pub fn at<'a, T>(v: &'a [T], i: usize, at: &str) -> &'a T { &v[index(i, v.len(), at)] }
#[inline(always)]
pub fn at_mut<'a, T>(v: &'a mut Vector<T>, i: usize, at: &str) -> &'a mut T { let i = index(i, v.len(), at); &mut v[i] }
/// An index that is always inside, which `ranges.rs` finds. A build with
/// `--debug` checks that, as `fits!` does.
#[inline(always)]
pub fn inside<'a, T>(v: &'a [T], i: usize, at: &str) -> &'a T {
    if cfg!(debug_assertions) && i >= v.len() { wrong_proof(i, v.len(), at) }
    // SAFETY: `i` is less than the length.
    unsafe { &*v.as_ptr().add(i) }
}
#[inline(always)]
pub fn inside_mut<'a, T>(v: &'a mut Vector<T>, i: usize, at: &str) -> &'a mut T {
    if cfg!(debug_assertions) && i >= v.len() { wrong_proof(i, v.len(), at) }
    // SAFETY: `i` is less than the length.
    unsafe { &mut *v.as_mut_ptr().add(i) }
}
stops! {
    fn wrong_proof(i: usize, len: usize, at: &str) {
        trap(&format!("a bug in the compiler: index {i} is out of bounds for length {len}"), at)
    }
}
pub fn vector_insert<T>(v: &mut Vector<T>, i: usize, x: T, at: &str) {
    if i > v.len() { trap(&format!("insert index {i} is out of bounds for length {}", v.len()), at) }
    super::vector_insert(v, i, x)
}
pub fn vector_remove<T>(v: &mut Vector<T>, i: usize, at: &str) -> T { let i = index(i, v.len(), at); super::vector_remove(v, i) }
pub fn vector_swap<T>(v: &mut Vector<T>, i: usize, j: usize, at: &str) {
    let (i, j) = (index(i, v.len(), at), index(j, v.len(), at));
    super::vector_swap(v, i, j)
}
pub fn vector_split_off<T>(v: &mut Vector<T>, i: usize, at: &str) -> Vector<T> {
    if i > v.len() { trap(&format!("index {i} is out of bounds for length {}", v.len()), at) }
    super::vector_split_off(v, i)
}
#[inline(always)]
fn is_inside(r: &Range<usize>, len: usize, at: &str) {
    if r.start > r.end || r.end > len {
        trap(&format!("the range {}..{} is out of bounds for length {len}", r.start, r.end), at)
    }
}
pub fn vector_cut<T>(v: impl Into<Vector<T>>, r: Range<usize>, at: &str) -> Vector<T> {
    let mut v = v.into();
    is_inside(&r, v.len(), at);
    drop(super::vector_split_off(&mut v, r.end));
    if r.start == 0 { v } else { super::vector_split_off(&mut v, r.start) }
}
pub fn vector_cut_from<T>(v: impl Into<Vector<T>>, start: usize, at: &str) -> Vector<T> {
    let v = v.into();
    let end = v.len();
    vector_cut(v, Range { start, end }, at)
}
pub fn vector_slice<T: Copy>(v: &Vector<T>, r: Range<usize>, at: &str) -> Vector<T> {
    is_inside(&r, v.len(), at);
    super::vector_slice(v, r.start, r.end)
}
pub fn vector_slice_from<T: Copy>(v: &Vector<T>, start: usize, at: &str) -> Vector<T> {
    vector_slice(v, Range { start, end: v.len() }, at)
}
/// The items of a part, with a header that makes them a Vector to read. The
/// block isn't its own, so it isn't freed.
pub(super) struct Part<'a, T>(std::mem::ManuallyDrop<Vector<T>>, std::marker::PhantomData<&'a T>);
impl<T> std::ops::Deref for Part<'_, T> {
    type Target = Vector<T>;
    #[inline(always)]
    fn deref(&self) -> &Vector<T> { &self.0 }
}
#[inline(always)]
pub(super) fn vector_part<'a, T>(v: &'a Vector<T>, r: Range<usize>, at: &str) -> Part<'a, T> {
    is_inside(&r, v.len(), at);
    let mut part: Vector<T> = Vector::default();
    // SAFETY: the items from `start` on are in the block of `v`. A `&mut` part changes them,
    // so this doesn't go through a `&[T]`.
    part.f_block.f_start = unsafe { v.f_block.f_start.add(r.start) };
    (part.f_block.f_size, part.f_count) = (r.end - r.start, r.end - r.start);
    Part(std::mem::ManuallyDrop::new(part), std::marker::PhantomData)
}
#[inline(always)]
pub(super) fn vector_part_from<'a, T>(v: &'a Vector<T>, start: usize, at: &str) -> Part<'a, T> {
    vector_part(v, Range { start, end: v.len() }, at)
}
/// The same for items with borrows in them. It has the header itself, so a
/// `let` of a borrow of it keeps that.
pub(super) struct BorrowsPart<'a, T, E>(Part<'a, T>, std::marker::PhantomData<E>);
#[inline(always)]
pub(super) fn borrows_part<'a, T, E>(part: Part<'a, T>) -> BorrowsPart<'a, T, E> { BorrowsPart(part, std::marker::PhantomData) }
impl<T, E> std::ops::Deref for BorrowsPart<'_, T, E> {
    type Target = Borrows<T, E>;
    #[inline(always)]
    fn deref(&self) -> &Borrows<T, E> { lent_borrows(&self.0) }
}
/// The compiler only writes this where what comes out can't have the borrow
/// of the header in it, by its type.
#[inline(always)]
pub(super) fn lend<'a, T>(part: &Part<'a, T>) -> &'a Vector<T> {
    // SAFETY: the header lasts longer than the call it is an argument of.
    unsafe { &*std::ptr::from_ref::<Vector<T>>(part) }
}
pub fn vector_append<T: Copy>(v: &mut Vector<T>, from: &Vector<T>, start: usize, end: usize, at: &str) {
    let items = from.get(start..end).unwrap_or_else(|| trap("these items aren't in the Vector", at));
    super::vector_append(v, items.as_ptr().cast_mut(), items.len())
}
pub fn vector_sort<T: Ord>(v: &mut Vector<T>) { v.sort() }
/// Equal numbers can't be told apart, so their order doesn't matter. The sort
/// that keeps it is only faster for numbers that are mostly in order.
pub fn vector_sort_numbers<T: Ord + Copy>(v: &mut Vector<T>) {
    let falls = v.windows(2).filter(|w| w[0] > w[1]).count();
    if falls < v.len() / 8 { v.sort() } else { v.sort_unstable() }
}
pub fn vector_sort_by<T, K: Ord>(v: &mut Vector<T>, key: impl FnMut(&T) -> K) { v.sort_by_cached_key(key) }
pub fn vector_sort_with<T>(v: &mut Vector<T>, mut order: impl FnMut(&T, &T) -> i32) {
    v.sort_by(|a, b| order(a, b).cmp(&0))
}
pub fn range_len<T: Int>(r: Range<T>, at: &str) -> usize {
    usize::try_from(r.start.count_to(r.end)).unwrap_or_else(|_| trap("this range has too many numbers to count", at))
}
pub fn range_to_vector<T: Int>(r: &Range<T>) -> Vector<T> { r.iter().collect() }

pub fn items_count(it: impl Iterator) -> usize { it.count() }
/// Up to 255 of them can be counted in a byte, and Rust adds up many bytes at a time.
pub fn items_count_bytes<T: Copy>(items: std::slice::Iter<T>, mut test: impl FnMut(T) -> bool) -> usize {
    let parts = items.as_slice().chunks(255);
    parts.map(|part| part.iter().map(|x| test(*x) as u8).sum::<u8>() as usize).sum()
}
pub fn items_sum<T: Num>(it: impl Iterator<Item = T>, at: &str) -> T { it.fold(T::zero(), |a, x| a.add(x, at)) }
pub fn items_sum_fits<T: Num + Fits>(it: impl Iterator<Item = T>, at: &str) -> T { it.fold(T::zero(), |a, x| Fits::add(a, x, at)) }
pub fn items_max<T: PartialOrd>(it: impl Iterator<Item = T>, at: &str) -> Option<T> {
    it.reduce(|a, x| if order(&x, &a, at).is_gt() { x } else { a })
}
pub fn items_min<T: PartialOrd>(it: impl Iterator<Item = T>, at: &str) -> Option<T> {
    it.reduce(|a, x| if order(&x, &a, at).is_lt() { x } else { a })
}
pub fn items_is_empty<T>(mut it: impl Iterator<Item = T>) -> bool { it.next().is_none() }
pub fn items_contains<T: PartialEq>(mut it: impl Iterator<Item = T>, x: T) -> bool { it.any(|y| y == x) }
pub fn items_first<T>(mut it: impl Iterator<Item = T>) -> Option<T> { it.next() }
pub fn items_last<T>(mut it: impl DoubleEndedIterator<Item = T>) -> Option<T> { it.next_back() }
pub fn items_get<T>(mut it: impl Iterator<Item = T>, i: usize) -> Option<T> { it.nth(i) }
// The steps of a chain. They do nothing until something asks for an item. Their
// types have a name, so Rust knows that dropping one doesn't use what it borrows.
use std::iter::{Enumerate, Filter, Map as Mapped, Skip, Take, Zip};
pub fn steps_map<I: Iterator, U, F: FnMut(I::Item) -> U>(it: I, f: F) -> Mapped<I, F> { it.map(f) }
pub fn steps_filter<I: Iterator, F: FnMut(&I::Item) -> bool>(it: I, f: F) -> Filter<I, F> { it.filter(f) }
pub fn steps_filter_copied<I: Iterator<Item: Copy>, F: FnMut(I::Item) -> bool>(it: I, f: F) -> FilterCopied<I, F> { FilterCopied(it, f) }
/// For the parts of a text, or copies of them.
pub fn steps_filter_parts<T: std::borrow::Borrow<String>>(it: impl Iterator<Item = T>, mut f: impl FnMut(&String) -> bool) -> impl Iterator<Item = T> {
    it.filter(move |part| f(<T as std::borrow::Borrow<String>>::borrow(part)))
}
pub fn steps_enumerate<I: Iterator>(it: I) -> Enumerate<I> { it.enumerate() }
pub fn steps_take<I: Iterator>(it: I, n: usize) -> Take<I> { it.take(n) }
pub fn steps_skip<I: Iterator>(it: I, n: usize) -> Skip<I> { it.skip(n) }
pub fn steps_zip<A: Iterator, B: Iterator>(a: A, b: B) -> Zip<A, B> { a.zip(b) }
pub fn steps_zip_in_turn<A: Iterator, B: Iterator>(a: A, b: B) -> InTurn<A, B> { InTurn(a, b) }
pub fn steps_next<W, T, F: FnMut(&mut W) -> Option<T>>(walk: W, next: F) -> Next<W, F> { Next(walk, next) }
pub struct Next<W, F>(W, F);
impl<W, T, F: FnMut(&mut W) -> Option<T>> Iterator for Next<W, F> {
    type Item = T;
    #[inline]
    fn next(&mut self) -> Option<T> { (self.1)(&mut self.0) }
}
pub fn items_collect<T>(it: impl Iterator<Item = T>) -> Vector<T> { it.collect() }

pub struct FilterCopied<I, F>(I, F);
impl<I: Iterator<Item: Copy>, F: FnMut(I::Item) -> bool> Iterator for FilterCopied<I, F> {
    type Item = I::Item;
    #[inline]
    fn next(&mut self) -> Option<I::Item> { let f = &mut self.1; self.0.find(|x| f(*x)) }
    #[inline]
    fn fold<A, G: FnMut(A, I::Item) -> A>(mut self, start: A, mut add: G) -> A {
        self.0.fold(start, |all, x| if (self.1)(x) { add(all, x) } else { all })
    }
}
/// Rust's `zip` may leave out the last `next` of the longer one, and the steps
/// before it can print.
pub struct InTurn<A, B>(A, B);
impl<A: Iterator, B: Iterator> Iterator for InTurn<A, B> {
    type Item = (A::Item, B::Item);
    #[inline]
    fn next(&mut self) -> Option<Self::Item> { Some((self.0.next()?, self.1.next()?)) }
    fn size_hint(&self) -> (usize, Option<usize>) { (self.0.size_hint().0.min(self.1.size_hint().0), None) }
}
/// All the steps run for every item, where `items_last` starts at the end.
pub fn steps_last<T>(it: impl Iterator<Item = T>) -> Option<T> { it.last() }
pub fn items_join<T: Show>(it: impl Iterator<Item = T>, sep: &String) -> String {
    let mut s = String::new();

    for (i, x) in it.enumerate() {
        if i > 0 { s.push_str(sep) }
        x.display(&mut s);
    }

    s
}
pub fn items_find<T>(mut it: impl Iterator<Item = T>, f: impl FnMut(&T) -> bool) -> Option<T> { it.find(f) }
pub fn items_find_copied<T: Copy>(mut it: impl Iterator<Item = T>, mut f: impl FnMut(T) -> bool) -> Option<T> { it.find(|x| f(*x)) }
pub fn items_any<T>(mut it: impl Iterator<Item = T>, f: impl FnMut(T) -> bool) -> bool { it.any(f) }
pub fn items_all<T>(mut it: impl Iterator<Item = T>, f: impl FnMut(T) -> bool) -> bool { it.all(f) }
pub fn items_fold<T, A>(it: impl Iterator<Item = T>, a: A, f: impl FnMut(A, T) -> A) -> A { it.fold(a, f) }

pub fn option_is_some<T>(x: &Option<T>) -> bool { x.is_some() }
pub fn option_is_none<T>(x: &Option<T>) -> bool { x.is_none() }
pub fn option_unwrap<T>(x: Option<T>, at: &str) -> T { x.unwrap_or_else(|| trap("called `unwrap` on None", at)) }
pub fn option_expect<T>(x: Option<T>, m: &String, at: &str) -> T { x.unwrap_or_else(|| trap(m, at)) }
pub fn option_unwrap_or<T>(x: Option<T>, d: T) -> T { x.unwrap_or(d) }
pub fn option_unwrap_or_else<T>(x: Option<T>, f: impl FnOnce() -> T) -> T { x.unwrap_or_else(f) }
pub fn option_map<T, U>(x: Option<T>, f: impl FnOnce(T) -> U) -> Option<U> { x.map(f) }
pub fn result_is_ok<T, E>(x: &Result<T, E>) -> bool { x.is_ok() }
pub fn result_is_err<T, E>(x: &Result<T, E>) -> bool { x.is_err() }
pub fn result_unwrap<T, E: Show>(x: Result<T, E>, at: &str) -> T {
    x.unwrap_or_else(|e| {
        let mut s = text("called `unwrap` on Err");
        payload(&e, &mut s);
        trap(&s, at)
    })
}
pub fn result_expect<T, E>(x: Result<T, E>, m: &String, at: &str) -> T { x.unwrap_or_else(|_| trap(m, at)) }
pub fn result_unwrap_or<T, E>(x: Result<T, E>, d: T) -> T { x.unwrap_or(d) }
pub fn result_map<T, U, E>(x: Result<T, E>, f: impl FnOnce(T) -> U) -> Result<U, E> { x.map(f) }
pub fn result_map_err<T, E, F>(x: Result<T, E>, f: impl FnOnce(E) -> F) -> Result<T, F> { x.map_err(f) }

// ---- raw memory: `unsafe` is checked in the Nozomi code

pub fn debug_check(ok: bool, at: &str) {
    if cfg!(debug_assertions) && !ok { trap("an unsafe operation was used outside its rules", at) }
}

pub fn alloc<T>(count: usize) -> *mut T {
    let layout = std::alloc::Layout::array::<T>(count).unwrap_or_else(|_| trap("this is too much memory", "alloc"));
    if layout.size() == 0 { return std::ptr::dangling_mut() }
    let p = unsafe { std::alloc::alloc(layout) };
    if p.is_null() { std::alloc::handle_alloc_error(layout) }
    p.cast()
}
/// For the start of a `Block`: `alloc` never gives a null pointer. So Rust can
/// use null for the `None` of a `String?`.
#[inline(always)]
pub const fn start_of<T>(p: *mut T) -> std::ptr::NonNull<T> {
    unsafe { std::ptr::NonNull::new_unchecked(p) }
}
const _: () = assert!(size_of::<Option<String>>() == size_of::<String>());
pub fn free<T>(p: *mut T, count: usize) {
    let Ok(layout) = std::alloc::Layout::array::<T>(count) else { return };
    if layout.size() > 0 { unsafe { std::alloc::dealloc(p.cast(), layout) } }
}
/// Moves the first items to memory for `count` of them, or gives the same memory
/// another size.
pub fn resize<T>(p: *mut T, old: usize, count: usize) -> *mut T {
    let layout = |n| std::alloc::Layout::array::<T>(n).unwrap_or_else(|_| trap("this is too much memory", "resize"));
    let (before, after) = (layout(old), layout(count));
    if before.size() == 0 { return alloc(count) }

    if after.size() == 0 {
        free(p, old);
        return std::ptr::dangling_mut();
    }

    // SAFETY: the caller got `p` from `alloc` with `old`, and neither size is 0.
    let p = unsafe { std::alloc::realloc(p.cast(), before, after.size()) };
    if p.is_null() { std::alloc::handle_alloc_error(after) }
    p.cast()
}
pub trait Pointer: Copy { type To; fn at(self) -> *const Self::To; fn add(self, n: usize) -> Self; }
impl<T> Pointer for *mut T { type To = T; fn at(self) -> *const T { self } fn add(self, n: usize) -> Self { unsafe { self.add(n) } } }
impl<T> Pointer for *const T { type To = T; fn at(self) -> *const T { self } fn add(self, n: usize) -> Self { unsafe { self.add(n) } } }
pub fn ptr_null<T>() -> *const T { std::ptr::null() }
pub fn ptr_null_mut<T>() -> *mut T { std::ptr::null_mut() }
pub fn ptr_from_mut<T>(x: &mut T) -> *mut T { x }
pub fn ptr_from_ref<T>(x: &T) -> *const T { x }
pub fn ptr_as_const<T>(p: *mut T) -> *const T { p }
pub fn ptr_is_null<P: Pointer>(p: P) -> bool { p.at().is_null() }
pub fn ptr_add<P: Pointer>(p: P, n: usize) -> P { p.add(n) }
pub fn ptr_read<P: Pointer>(p: P) -> P::To { unsafe { p.at().read() } }
pub fn ptr_write<T>(p: *mut T, x: T) { unsafe { p.write(x) } }
pub fn ptr_drop_in_place<T>(p: *mut T) { unsafe { p.drop_in_place() } }
pub fn ptr_copy_from<T>(to: *mut T, from: *mut T, count: usize) {
    if size_of::<T>() == 1 && count <= 16 { return unsafe { copy_few(to.cast(), from.cast(), count) } }
    unsafe { std::ptr::copy(from, to, count) }
}
/// Copies up to 16 bytes. Most texts are this short, and a call to `memmove`
/// takes longer than the copy.
#[inline(always)]
unsafe fn copy_few(to: *mut u8, from: *const u8, count: usize) {
    /// The first `N` bytes and the last `N`, which may overlap. All are read
    /// before any is written.
    #[inline(always)]
    unsafe fn both_ends<const N: usize>(to: *mut u8, from: *const u8, count: usize) {
        type Bytes<const N: usize> = [std::mem::MaybeUninit<u8>; N];

        unsafe {
            let first = from.cast::<Bytes<N>>().read();
            let last = from.add(count - N).cast::<Bytes<N>>().read();
            to.cast::<Bytes<N>>().write(first);
            to.add(count - N).cast::<Bytes<N>>().write(last);
        }
    }

    unsafe {
        match count {
            8.. => both_ends::<8>(to, from, count),
            4.. => both_ends::<4>(to, from, count),
            2.. => both_ends::<2>(to, from, count),
            1 => both_ends::<1>(to, from, count),
            0 => {}
        }
    }
}
pub fn ptr_place<'a, T>(p: *const T) -> &'a T { unsafe { &*p } }
pub fn ptr_place_mut<'a, T>(p: *mut T) -> &'a mut T { unsafe { &mut *p } }
impl<T> Show for *mut T { fn debug(&self, out: &mut String) { out.push_str("*mut") } }
impl<T> Show for *const T { fn debug(&self, out: &mut String) { out.push_str("*mut") } }

pub fn default<T: Default>() -> T { T::default() }
pub fn replace<T>(place: &mut T, new: T) -> T { std::mem::replace(place, new) }

pub fn io_read_all() -> String {
    flush();
    std::io::read_to_string(std::io::stdin()).unwrap_or_else(|e| trap(&e.to_string(), "standard input")).into()
}
pub fn io_read_line() -> Option<String> {
    flush();
    let mut line = std::string::String::new();

    match std::io::stdin().read_line(&mut line) {
        Ok(0) => None,
        Ok(_) => {
            line.truncate(line.trim_end_matches(['\n', '\r']).len());
            Some(line.into())
        }
        Err(e) => trap(&e.to_string(), "standard input"),
    }
}

// ---- atomics

/// What an `Atomic` can hold.
pub trait AtomicValue: Copy {
    type Cell: Send + Sync;
    fn cell(self) -> Self::Cell;
    fn load(c: &Self::Cell, o: Order) -> Self;
    fn store(c: &Self::Cell, x: Self, o: Order);
    fn swap(c: &Self::Cell, x: Self, o: Order) -> Self;
}
pub trait AtomicInt: AtomicValue + Int {
    fn add_to(c: &Self::Cell, x: Self, o: Order) -> Self;
    fn sub_from(c: &Self::Cell, x: Self, o: Order) -> Self;
}
macro_rules! atomic_value { ($t:ty, $a:ty) => { impl AtomicValue for $t {
    type Cell = $a;
    fn cell(self) -> $a { <$a>::new(self) }
    #[inline(always)] fn load(c: &$a, o: Order) -> $t { c.load(o) }
    #[inline(always)] fn store(c: &$a, x: $t, o: Order) { c.store(x, o) }
    #[inline(always)] fn swap(c: &$a, x: $t, o: Order) -> $t { c.swap(x, o) }
} } }
macro_rules! atomic_ints { ($($t:ident $a:ident)*) => { $(
    atomic_value!($t, std::sync::atomic::$a);
    impl AtomicInt for $t {
        #[inline(always)] fn add_to(c: &Self::Cell, x: $t, o: Order) -> $t { c.fetch_add(x, o) }
        #[inline(always)] fn sub_from(c: &Self::Cell, x: $t, o: Order) -> $t { c.fetch_sub(x, o) }
    }
)* } }
atomic_value!(bool, AtomicBool);
atomic_ints!(i8 AtomicI8 i16 AtomicI16 i32 AtomicI32 i64 AtomicI64 isize AtomicIsize);
atomic_ints!(u8 AtomicU8 u16 AtomicU16 u32 AtomicU32 u64 AtomicU64 usize AtomicUsize);

pub struct Atomic<T: AtomicValue>(T::Cell);
/// For a struct that holds one: the copy starts at the value of this moment.
impl<T: AtomicValue> Clone for Atomic<T> {
    fn clone(&self) -> Self { Atomic(T::load(&self.0, Order::SeqCst).cell()) }
}
pub fn atomic_new<T: AtomicValue>(x: T) -> Atomic<T> { Atomic(x.cell()) }
#[inline(always)]
pub fn atomic_load<T: AtomicValue>(a: &Atomic<T>, o: Order) -> T { T::load(&a.0, o) }
#[inline(always)]
pub fn atomic_store<T: AtomicValue>(a: &Atomic<T>, x: T, o: Order) { T::store(&a.0, x, o) }
#[inline(always)]
pub fn atomic_swap<T: AtomicValue>(a: &Atomic<T>, x: T, o: Order) -> T { T::swap(&a.0, x, o) }
/// Traps on overflow like `+`. The hardware has already wrapped by then, but
/// the program ends here.
#[inline(always)]
pub fn atomic_fetch_add<T: AtomicInt>(a: &Atomic<T>, x: T, o: Order, at: &str) -> T {
    let old = T::add_to(&a.0, x, o);
    old.add(x, at);
    old
}
#[inline(always)]
pub fn atomic_fetch_sub<T: AtomicInt>(a: &Atomic<T>, x: T, o: Order, at: &str) -> T {
    let old = T::sub_from(&a.0, x, o);
    old.sub(x, at);
    old
}

/// The hash of a map's key: each word is folded into a 128-bit product, as
/// foldhash and wyhash do.
pub fn hash<K: Hash>(key: &K, seed: u64) -> u64 {
    let mut h = Folded(seed);
    key.hash(&mut h);
    h.0
}
/// The 8 bytes from `at` on, the first one in the lowest place.
pub fn eight_bytes(bytes: &[u8], at: usize) -> u64 { u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) }
pub fn trailing_zeros(x: u64) -> u32 { x.trailing_zeros() }
struct Folded(u64);
impl Folded {
    #[inline(always)]
    fn word(&mut self, x: u64) { self.words(x, 0x9E37_79B9_7F4A_7C15) }
    #[inline(always)]
    fn words(&mut self, x: u64, y: u64) {
        let product = (self.0 ^ x) as u128 * y as u128;
        self.0 = product as u64 ^ (product >> 64) as u64;
    }
}
impl std::hash::Hasher for Folded {
    /// Sixteen bytes at a time, where the last ones may overlap those before
    /// them. Texts below 8 bytes all go the same way: words of different
    /// lengths would make the processor guess wrong.
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let n = bytes.len();
        let eight = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
        let mixed = self.0.rotate_left(32) ^ 0x9E37_79B9_7F4A_7C15 ^ n as u64;

        if n < 8 {
            let mut all = [0; 8];
            all[..n].copy_from_slice(bytes);
            return self.words(u64::from_le_bytes(all), mixed);
        }

        let last = n.saturating_sub(16);
        for i in (0..last).step_by(16) { self.words(eight(i), eight(i + 8) ^ mixed) }
        self.words(eight(last), eight(n - 8) ^ mixed);
    }
    fn write_u8(&mut self, x: u8) { self.word(x as u64) }
    fn write_u32(&mut self, x: u32) { self.word(x as u64) }
    fn write_u64(&mut self, x: u64) { self.word(x) }
    fn write_usize(&mut self, x: usize) { self.word(x as u64) }
    fn finish(&self) -> u64 { self.0 }
}
/// 32 bits nobody can predict, for seeding `Random`.
pub fn entropy() -> u32 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish() as u32
}

/// The nanoseconds since the first time that a program asked.
pub fn time_now() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_nanos() as u64
}
mod arguments {
// What the arguments of a program say. `nozomi run` uses this file, and a
// built program has it as a module, so both read them alike.

/// A parameter of `main`: its name, and whether it is a flag, has a default
/// and is a switch, which takes no value.
pub type Parameter<'a> = (&'a str, bool, bool, bool);

pub struct Given {
    pub positional: Vec<String>,
    /// The value of each flag, but none for a switch.
    pub flags: Vec<(String, Option<String>)>,
}

pub fn usage(parameters: &[Parameter]) -> String {
    let mut text = String::from("usage: main");

    for &(name, is_flag, has_default, _) in parameters {
        text.push_str(&match (is_flag, has_default) {
            (true, true) => format!(" [{}]", dashed(name)),
            (true, false) => format!(" {} VALUE", dashed(name)),
            _ => format!(" {}", name.to_uppercase()),
        });
    }

    text
}

/// If the arguments don't fit, what to print.
pub fn read(parameters: &[Parameter], arguments: Vec<String>) -> Result<Given, String> {
    if arguments.iter().take_while(|a| *a != "--").any(|a| a == "--help") {
        return Err(usage(parameters));
    }

    let mut given = Given { positional: Vec::new(), flags: Vec::new() };
    let mut left = arguments.into_iter();

    while let Some(argument) = left.next() {
        if argument == "--" {
            given.positional.extend(left);
            break;
        }

        let Some(name) = argument.strip_prefix("--") else {
            given.positional.push(argument);
            continue;
        };
        let name = name.replace('-', "_");
        let Some(&(.., is_switch)) = parameters.iter().find(|p| p.1 && p.0 == name) else {
            return Err(format!("{}\n{}", unknown(parameters, &argument), usage(parameters)));
        };
        let value = if is_switch { None } else { left.next() };

        if value.is_none() && !is_switch {
            return Err(format!("`{argument}` needs a value\n{}", usage(parameters)));
        }

        given.flags.push((name, value));
    }

    Ok(given)
}

fn unknown(parameters: &[Parameter], argument: &str) -> String {
    let (written, value) = argument.split_once('=').unwrap_or((argument, ""));
    let flags = parameters.iter().filter(|p| p.1).map(|p| (distance(written, &dashed(p.0)), p));
    let near = flags.filter(|(distance, _)| *distance <= 2 && distance * 2 <= written.len() - 2).min();

    let hint = match near {
        Some((_, &(name, .., false))) if !value.is_empty() => format!(": did you mean `{} {value}`?", dashed(name)),
        Some((_, &(name, ..))) => format!(": did you mean `{}`?", dashed(name)),
        None => String::new(),
    };

    format!("there is no flag `{argument}`{hint}")
}

fn dashed(name: &str) -> String {
    format!("--{}", name.replace('_', "-"))
}

/// How many letters to change, add or remove to make `a` out of `b`.
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut before: Vec<usize> = (0..=b.len()).collect();

    for (i, x) in a.chars().enumerate() {
        let mut row = vec![i + 1];

        for (j, y) in b.iter().enumerate() {
            let changed = before[j] + usize::from(x != *y);
            row.push(changed.min(before[j + 1] + 1).min(row[j] + 1));
        }

        before = row;
    }

    before[b.len()]
}
}
// ---- What a crate for Rust code has instead of `program.rs`: an error is a
// panic, and all else is up to the program that uses it.

pub fn flush() {
    _ = std::io::stdout().flush();
}
pub fn line() -> String {
    super::string_with_capacity(64)
}
pub fn print(text: String) {
    println!("{}", &*text)
}
pub fn eprint(text: String) {
    eprintln!("{}", &*text)
}
pub fn log(text: String) {
    eprintln!("[log] {}", &*text)
}

fn stop(message: &str, at: &str, more: &str) -> ! {
    let place = if at.is_empty() { std::string::String::new() } else { format!("\n --> {at}") };
    panic!("{message}{place}{more}")
}

pub fn message(e: Error) -> std::string::String {
    rust_text(e.0)
}

/// For `Env.args`.
fn command_line() -> Vec<std::string::String> {
    std::env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect()
}

/// Its threads can end, so they keep no memory.
fn keep_blocks() {}

/// The threads of a `par for` stay, so a panic doesn't end one. It goes on in the
/// thread that waits for all of them: `run` returns when they are done.
fn with_panics(job: &(dyn Fn() + Sync), run: impl FnOnce(&(dyn Fn() + Sync))) {
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
    let first = Mutex::new(None);

    run(&|| {
        // What the panic left behind is only seen by who catches it again.
        if let Err(panic) = catch_unwind(AssertUnwindSafe(job)) {
            first.lock().unwrap().get_or_insert(panic);
        }
    });

    if let Some(panic) = first.into_inner().unwrap() {
        resume_unwind(panic)
    }
}

/// Tasks borrow from each other, so a panic can't leave them one by one: with it, the
/// process ends.
struct EndsHere;
impl Drop for EndsHere {
    fn drop(&mut self) {
        eprintln!("error: this can't be caught, because it happened while tasks were running");
        std::process::abort()
    }
}

// ---- the SIMD types that `std/core/string.nz` searches with

// `lanes.rs` needs an unstable part of Rust. A program without SIMD types of
// its own gets this instead, which any `rustc` can compile: only `u8x8`,
// `u8x16` and `u8x64`, in one or four registers of sixteen bytes.

#[derive(Clone, Copy)]
pub struct Lanes<T, const N: usize>([sixteen::Bytes; 4], std::marker::PhantomData<T>);
/// All bits of a lane that is true are set.
#[derive(Clone, Copy)]
pub struct Flags<const N: usize>([sixteen::Bytes; 4]);

#[inline(always)]
pub fn lanes_all<T, const N: usize>(x: u8) -> Lanes<T, N> { Lanes([sixteen::all(x); 4], std::marker::PhantomData) }
#[inline(always)]
pub fn lanes_load<T, const N: usize>(items: &[u8], at: usize, place: &str) -> Lanes<T, N> {
    if items.len().checked_sub(N).is_none_or(|last| at > last) {
        trap("a search went past the end of its text", place)
    }

    let mut parts = [sixteen::all(0); 4];

    // SAFETY: there are N items from here on.
    unsafe {
        let start = items.as_ptr().add(at);
        if N == 8 { parts[0] = sixteen::load_eight(start) }
        for i in 0..N / 16 { parts[i] = start.add(16 * i).cast::<sixteen::Bytes>().read_unaligned() }
    }

    Lanes(parts, std::marker::PhantomData)
}
#[inline(always)]
pub fn lanes_equal<T: Copy, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> {
    Flags(std::array::from_fn(|i| sixteen::equal(a.0[i], b.0[i])))
}
/// Only for bytes, without a sign.
#[inline(always)]
pub fn lanes_less<T: Copy, const N: usize>(a: Lanes<T, N>, b: Lanes<T, N>) -> Flags<N> {
    Flags(std::array::from_fn(|i| sixteen::less(a.0[i], b.0[i])))
}
impl<const N: usize> std::ops::BitOr for Flags<N> {
    type Output = Self;
    #[inline(always)]
    fn bitor(self, o: Self) -> Self { Flags(std::array::from_fn(|i| sixteen::or(self.0[i], o.0[i]))) }
}
impl<const N: usize> std::ops::BitAnd for Flags<N> {
    type Output = Self;
    #[inline(always)]
    fn bitand(self, o: Self) -> Self { Flags(std::array::from_fn(|i| sixteen::and(self.0[i], o.0[i]))) }
}
impl<const N: usize> std::ops::Not for Flags<N> {
    type Output = Self;
    #[inline(always)]
    fn not(self) -> Self { Flags(std::array::from_fn(|i| sixteen::equal(self.0[i], sixteen::all(0)))) }
}
/// Is one of them true?
#[inline(always)]
pub fn lanes_any<const N: usize>(x: Flags<N>) -> bool {
    if N == 64 { sixteen::any(x.0) } else { lanes_each_place(x).bits != 0 }
}

/// The places that are true: one bit for each lane, `1 << shift` bits apart.
pub struct Places { bits: u64, shift: u32 }
impl Iterator for Places {
    type Item = usize;
    #[inline(always)]
    fn next(&mut self) -> Option<usize> {
        if self.bits == 0 { return None }
        let place = self.bits.trailing_zeros() >> self.shift;
        self.bits &= self.bits - 1;
        Some(place as usize)
    }
}
/// For eight or sixteen lanes.
#[inline(always)]
pub fn lanes_each_place<const N: usize>(x: Flags<N>) -> Places {
    if N == 8 {
        // The lanes are the bytes of one number.
        Places { bits: sixteen::first_eight(x.0[0]) & 0x0101_0101_0101_0101, shift: 3 }
    } else {
        Places { bits: sixteen::bits(x.0[0]), shift: sixteen::SHIFT }
    }
}

// SAFETY, for all of these: every ARM processor of 64 bits has NEON.
#[cfg(target_arch = "aarch64")]
mod sixteen {
    use std::arch::aarch64::*;
    pub type Bytes = uint8x16_t;
    pub const SHIFT: u32 = 2;
    #[inline(always)]
    pub fn all(x: u8) -> Bytes { unsafe { vdupq_n_u8(x) } }

    #[inline(always)]
    pub unsafe fn load_eight(start: *const u8) -> Bytes {
        unsafe { vcombine_u8(start.cast::<uint8x8_t>().read_unaligned(), vdup_n_u8(0)) }
    }

    #[inline(always)]
    pub fn equal(a: Bytes, b: Bytes) -> Bytes { unsafe { vceqq_u8(a, b) } }
    #[inline(always)]
    pub fn and(a: Bytes, b: Bytes) -> Bytes { unsafe { vandq_u8(a, b) } }
    #[inline(always)]
    pub fn or(a: Bytes, b: Bytes) -> Bytes { unsafe { vorrq_u8(a, b) } }
    #[inline(always)]
    pub fn less(a: Bytes, b: Bytes) -> Bytes { unsafe { vcltq_u8(a, b) } }
    #[inline(always)]
    pub fn any([a, b, c, d]: [Bytes; 4]) -> bool {
        unsafe { vmaxvq_u8(vorrq_u8(vorrq_u8(a, b), vorrq_u8(c, d))) != 0 }
    }
    #[inline(always)]
    pub fn first_eight(x: Bytes) -> u64 { unsafe { vgetq_lane_u64::<0>(vreinterpretq_u64_u8(x)) } }
    /// ARM has no instruction that takes one bit of each byte, but it can halve
    /// sixteen bytes to four bits each.
    #[inline(always)]
    pub fn bits(x: Bytes) -> u64 {
        let halves = unsafe { vshrn_n_u16::<4>(vreinterpretq_u16_u8(x)) };
        unsafe { vget_lane_u64::<0>(vreinterpret_u64_u8(halves)) & 0x1111_1111_1111_1111 }
    }
}
// SAFETY, for all of these: every x86 processor of 64 bits has SSE2.
#[cfg(target_arch = "x86_64")]
mod sixteen {
    use std::arch::x86_64::*;
    pub type Bytes = __m128i;
    pub const SHIFT: u32 = 0;
    #[inline(always)]
    pub fn all(x: u8) -> Bytes { unsafe { _mm_set1_epi8(x as i8) } }
    #[inline(always)]
    pub unsafe fn load_eight(start: *const u8) -> Bytes { unsafe { _mm_loadl_epi64(start.cast()) } }
    #[inline(always)]
    pub fn equal(a: Bytes, b: Bytes) -> Bytes { unsafe { _mm_cmpeq_epi8(a, b) } }
    #[inline(always)]
    pub fn and(a: Bytes, b: Bytes) -> Bytes { unsafe { _mm_and_si128(a, b) } }
    #[inline(always)]
    pub fn or(a: Bytes, b: Bytes) -> Bytes { unsafe { _mm_or_si128(a, b) } }
    /// x86 only compares bytes with a sign, but it knows the larger one of two.
    #[inline(always)]
    pub fn less(a: Bytes, b: Bytes) -> Bytes {
        unsafe { _mm_andnot_si128(_mm_cmpeq_epi8(_mm_max_epu8(a, b), a), _mm_set1_epi8(-1)) }
    }
    #[inline(always)]
    pub fn any([a, b, c, d]: [Bytes; 4]) -> bool {
        bits(unsafe { _mm_or_si128(_mm_or_si128(a, b), _mm_or_si128(c, d)) }) != 0
    }
    #[inline(always)]
    pub fn first_eight(x: Bytes) -> u64 { unsafe { _mm_cvtsi128_si64(x) as u64 } }
    #[inline(always)]
    pub fn bits(x: Bytes) -> u64 { unsafe { _mm_movemask_epi8(x) as u64 } }
}
#[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
mod sixteen {
    pub type Bytes = [u8; 16];
    pub const SHIFT: u32 = 0;
    pub fn all(x: u8) -> Bytes { [x; 16] }

    pub unsafe fn load_eight(start: *const u8) -> Bytes {
        let mut bytes = [0; 16];
        bytes[..8].copy_from_slice(unsafe { std::slice::from_raw_parts(start, 8) });
        bytes
    }

    pub fn equal(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| if a[i] == b[i] { 0xff } else { 0 }) }
    pub fn and(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| a[i] & b[i]) }
    pub fn or(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| a[i] | b[i]) }
    pub fn less(a: Bytes, b: Bytes) -> Bytes { std::array::from_fn(|i| if a[i] < b[i] { 0xff } else { 0 }) }
    pub fn any(all: [Bytes; 4]) -> bool { all.iter().flatten().any(|x| *x != 0) }
    pub fn first_eight(x: Bytes) -> u64 { u64::from_le_bytes(std::array::from_fn(|i| x[i])) }
    pub fn bits(x: Bytes) -> u64 { x.iter().rev().fold(0, |bits, x| bits << 1 | u64::from(x & 1)) }
}
}
