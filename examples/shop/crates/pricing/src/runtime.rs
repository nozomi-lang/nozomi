// Made by `nozomi build --crate ../../pricing/pricing.nz`. Changes here are lost.

impl Clone for String { fn clone(&self) -> Self { string_clone(nz::lend(self)) } }
impl Drop for String { fn drop(&mut self) { string_drop(self) } }
#[derive(PartialOrd, Ord)]
struct String {
    f_utf8: Vector<u8>,
}

impl<T: Clone> Clone for Vector<T> { fn clone(&self) -> Self { vector_clone(nz::lend(self)) } }
impl<T> Drop for Vector<T> { fn drop(&mut self) { vector_drop(self) } }
#[derive()]
struct Vector<T> {
    f_block: Block<T>,
    f_count: usize,
    items: std::marker::PhantomData<(T,)>,
}

impl<T: Clone> Clone for Block<T> { fn clone(&self) -> Self { nz::trap("a `Block` can't be copied: it has a destructor and no `impl Clone`", "") } }
impl<T> Drop for Block<T> { fn drop(&mut self) { drop_0771684(self) } }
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

impl PartialEq for Nozomi_Core_Map_399575 { fn eq(&self, o: &Self) -> bool { eq_0697399(self, o) } }
impl Eq for Nozomi_Core_Map_399575 {}
#[derive(Clone)]
struct Nozomi_Core_Map_399575 {
    f_entries: Nozomi_Core_Entries_516439,
}
impl Nozomi_Core_Map_399575 {
    fn iter(&self) -> impl Iterator<Item = (nz::Str<'_>, &'_ u64)> {
        let e = &self.f_entries;
        // SAFETY: these are the entries that are there, and `self` is borrowed as long.
        nz::places(e.f_end, e.gaps()).map(|i| unsafe { &*e.f_block.f_start.add(i) }).map(|e| (nz::lend(&e.f_key), &e.f_value))
    }
    fn iter_mut(&mut self) -> impl Iterator<Item = (nz::Str<'_>, &mut u64)> {
        let e = &self.f_entries;
        // SAFETY: as in `iter`, and each one is lent once.
        nz::places(e.f_end, e.gaps()).map(|i| unsafe { &mut *e.f_block.f_start.cast_mut().add(i) }).map(|e| (nz::lend(&e.f_key), &mut e.f_value))
    }
    fn into_iter(self) -> impl Iterator<Item = (String, u64,)> {
        let e = std::mem::ManuallyDrop::new(self.f_entries);
        // SAFETY: nothing else uses or drops what `e` has, and these two free all of it.
        let _table = unsafe { std::ptr::read(&e.f_table) };
        unsafe { nz::together(e.f_block.f_start.cast_mut(), e.f_block.f_size, e.f_end, e.gaps()) }.map(|e| (e.f_key, e.f_value,))
    }
}
impl Nozomi_Core_Entries_516439 {
    fn gaps(&self) -> &[u64] {
        let words = &self.f_table.f_words;
        // SAFETY: a table fills all of its words.
        let words = unsafe { std::slice::from_raw_parts(words.f_start.as_ptr(), words.f_size) };
        nz::gaps(words, self.f_table.f_last_group)
    }
}
impl Default for Nozomi_Core_Map_399575 {
    fn default() -> Self {
        let f_block = Block_778376 { f_start: std::ptr::dangling(), f_size: 0 };
        let f_table = Nozomi_Core_Table_1 { f_words: Block_785648 { f_start: std::ptr::NonNull::dangling(), f_size: 0 }, f_seed: 0, f_last_group: 0 };
        Nozomi_Core_Map_399575 { f_entries: Nozomi_Core_Entries_516439 { f_block, f_end: 0, f_table }.into() }
    }
}
impl nz::Show for Nozomi_Core_Map_399575 {
    fn debug(&self, out: &mut String) { nz::show_map(self.iter(), out) }
}

#[derive(Clone)]
struct Nozomi_Core_Map_Entry_119772 {
    f_key: String,
    f_value: u64,
}
impl nz::Show for Nozomi_Core_Map_Entry_119772 {
    fn debug(&self, out: &mut String) {
        out.push_str("Entry { ");
        out.push_str("key: ");
        self.f_key.debug(out);
        out.push_str(", value: ");
        self.f_value.debug(out);
        out.push_str(" }");
    }
}

impl ::std::fmt::Debug for Nozomi_Core_Map_Entry_119772 { fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { nz::rust_debug(self, f) } }
impl Clone for Nozomi_Core_Entries_516439 { fn clone(&self) -> Self { clone_0646928(self) } }
impl Drop for Nozomi_Core_Entries_516439 { fn drop(&mut self) { drop_0604301(self) } }
#[derive()]
struct Nozomi_Core_Entries_516439 {
    f_block: Block_778376,
    f_end: usize,
    f_table: Nozomi_Core_Table_1,
}
impl nz::Show for Nozomi_Core_Entries_516439 {
    fn debug(&self, out: &mut String) {
        out.push_str("Entries { ");
        out.push_str("block: ");
        self.f_block.debug(out);
        out.push_str(", end: ");
        self.f_end.debug(out);
        out.push_str(", table: ");
        self.f_table.debug(out);
        out.push_str(" }");
    }
}

impl ::std::fmt::Debug for Nozomi_Core_Entries_516439 { fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { nz::rust_debug(self, f) } }
unsafe impl Send for Block_778376 {}
unsafe impl Sync for Block_778376 {}
impl Clone for Block_778376 { fn clone(&self) -> Self { nz::trap("a `Block` can't be copied: it has a destructor and no `impl Clone`", "") } }
impl Drop for Block_778376 { fn drop(&mut self) { drop_0277951(self) } }
#[derive()]
struct Block_778376 {
    f_start: *const Nozomi_Core_Map_Entry_119772,
    f_size: usize,
}
impl nz::Show for Block_778376 {
    fn debug(&self, out: &mut String) {
        out.push_str("Block { ");
        out.push_str("start: ");
        self.f_start.cast_mut().debug(out);
        out.push_str(", size: ");
        self.f_size.debug(out);
        out.push_str(" }");
    }
}

impl ::std::fmt::Debug for Block_778376 { fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { nz::rust_debug(self, f) } }
impl Clone for Nozomi_Core_Table_1 { fn clone(&self) -> Self { clone_0274647(self) } }
#[derive()]
struct Nozomi_Core_Table_1 {
    f_words: Block_785648,
    f_seed: u32,
    f_last_group: u32,
}
impl nz::Show for Nozomi_Core_Table_1 {
    fn debug(&self, out: &mut String) {
        out.push_str("Table { ");
        out.push_str("words: ");
        self.f_words.debug(out);
        out.push_str(", seed: ");
        self.f_seed.debug(out);
        out.push_str(", last_group: ");
        self.f_last_group.debug(out);
        out.push_str(" }");
    }
}

impl ::std::fmt::Debug for Nozomi_Core_Table_1 { fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { nz::rust_debug(self, f) } }
unsafe impl Send for Block_785648 {}
unsafe impl Sync for Block_785648 {}
impl Clone for Block_785648 { fn clone(&self) -> Self { nz::trap("a `Block` can't be copied: it has a destructor and no `impl Clone`", "") } }
impl Drop for Block_785648 { fn drop(&mut self) { drop_0935294(self) } }
#[derive()]
struct Block_785648 {
    f_start: std::ptr::NonNull<u64>,
    f_size: usize,
}
impl nz::Show for Block_785648 {
    fn debug(&self, out: &mut String) {
        out.push_str("Block { ");
        out.push_str("start: ");
        self.f_start.as_ptr().debug(out);
        out.push_str(", size: ");
        self.f_size.debug(out);
        out.push_str(" }");
    }
}

impl ::std::fmt::Debug for Block_785648 { fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result { nz::rust_debug(self, f) } }
impl nz::Show for ::orders::Order {
    fn debug(&self, out: &mut String) { use nz::{RustDisplay, RustDebug, RustName}; (&nz::Rusty(self)).debugged("Order", out) }
}

impl nz::Show for ::orders::Status {
    fn debug(&self, out: &mut String) { use nz::{RustDisplay, RustDebug, RustName}; (&nz::Rusty(self)).debugged("Status", out) }
}

fn drop_0771684<T>(mut self_1: &'_ mut Block<T>, ) -> () {
{
nz::free(((*self_1).f_start.as_ptr()), ((*self_1).f_size), )
}
}

fn len_0336254(mut self_1: &'_ Nozomi_Core_Entries_516439, ) -> usize {
nz::Num::sub(((*self_1).f_end), gaps_0336254(self_1, ), "std/core/entries.nz:19:19")
}

fn len_036305(mut self_1: &'_ Nozomi_Core_Map_399575, ) -> usize {
len_0336254((&((*self_1).f_entries)), )
}

fn entry_from_0737949<'p0: 'r, 'in0: 'r, 'r>(mut self_1: &'p0 Nozomi_Core_Map_399575, mut start_2: usize, ) -> Option<(usize, nz::Str<'r>, u64,)> {
{
let mut place_3: usize = start_2;
'loop1: while ((*(&place_3) < *(&(((*self_1).f_entries).f_end))) && is_gap_0277642((&((*self_1).f_entries)), place_3, )) {
{
let by2 = 1_usize;
match &mut place_3 { place3 => *place3 = nz::Fits::add(*place3, by2, "std/core/map.nz:109:7") };

};
}
(if (*(&place_3) >= *(&(((*self_1).f_entries).f_end))) { return <Option<(usize, nz::Str<'_>, u64,)>>::None });
let mut entry_4: &Nozomi_Core_Map_Entry_119772 = at_060857((&((*self_1).f_entries)), place_3, );
<Option<(usize, nz::Str<'_>, u64,)>>::Some((place_3, nz::lend(&((*entry_4).f_key)), (*(&((*entry_4).f_value))), ), )
}
}

fn get_0977478(mut self_1: &'_ Nozomi_Core_Map_399575, mut key_2: nz::Str<'_>, ) -> Option<u64> {
{
'm1: { let mut on2 = place_of_0252253(self_1, nz::Str(&*key_2.0), hash_0953235(self_1, nz::Str(&*key_2.0), ), );
match (&on2) {
Some(_) => {
let Some(b3) = on2 else { unreachable!() };
let mut place_3 = b3;
break 'm1 <Option<u64>>::Some((*(&((*at_060857((&((*self_1).f_entries)), place_3, )).f_value))), );
}
None => {
break 'm1 <Option<u64>>::None;
}
_ => unreachable!()
} }
}
}

fn eq_0697399(mut self_1: &'_ Nozomi_Core_Map_399575, mut other_2: &'_ Nozomi_Core_Map_399575, ) -> bool {
{
(if (*(&len_036305(self_1, )) != *(&len_036305(other_2, ))) { return false });
let mut start_3: usize = 0_usize;
'loop1: loop {
{
let mut let2 = entry_from_0737949(self_1, start_3, );
if !(matches!((&let2), Some(t3))) { {
return true;

} }
let Some(b4) = let2 else { unreachable!() };
let (b5, b6, b7,) = b4;
let mut place_4 = b5;
let mut key_5 = nz::lend(b6);
let mut value_6 = b7;
let mut let8 = get_0977478(other_2, nz::Str(&*key_5.0), );
if !(matches!((&let8), Some(t9))) { {
return false;

} }
let Some(b10) = let8 else { unreachable!() };
let mut same_7 = b10;
(if (*(&value_6) != *(&same_7)) { return false });
let new11 = nz::Fits::add(place_4, 1_usize, "std/core/map.nz:247:15");
start_3 = new11;

};
}

}
}

fn drop_at_0205590(mut self_1: &'_ mut Block_778376, mut i_2: usize, ) -> () {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:22:5") });
nz::ptr_drop_in_place(nz::ptr_add(((*self_1).f_start.cast_mut()), i_2, ), )
}
}

fn drop_0604301(mut self_1: &'_ mut Nozomi_Core_Entries_516439, ) -> () {
{
'loop2: for item1 in 0_usize..((*self_1).f_end) {
let mut i_2 = item1;
{
(if (!is_gap_0277642((&(*self_1)), i_2, )) { {
drop_at_0205590((&mut ((*self_1).f_block)), i_2, )
} })
};
}

}
}

fn clone_0646928(mut self_1: &'_ Nozomi_Core_Entries_516439, ) -> Nozomi_Core_Entries_516439 {
{
let mut block_2: Block_778376 = new_0940196(len_0467610((&((*self_1).f_block)), ), );
'loop2: for item1 in 0_usize..((*self_1).f_end) {
let mut i_3 = item1;
{
(if (!is_gap_0277642(self_1, i_3, )) { {
{ let a3 = i_3; let a4 = nz::clone((&(*at_0978484((&((*self_1).f_block)), i_3, ))), ); write_0709140((&mut block_2), a3, a4, ) }
} })
};
}
Nozomi_Core_Entries_516439 { f_block: block_2, f_end: ((*self_1).f_end), f_table: clone_0274647((&((*self_1).f_table)), ), }
}
}

fn drop_0277951(mut self_1: &'_ mut Block_778376, ) -> () {
{
nz::free(((*self_1).f_start.cast_mut()), ((*self_1).f_size), )
}
}

fn clone_0274647(mut self_1: &'_ Nozomi_Core_Table_1, ) -> Nozomi_Core_Table_1 {
{
let mut words_2: Block_785648 = new_0200207(len_0789937((&((*self_1).f_words)), ), );
'loop2: for item1 in 0_usize..(len_0789937((&((*self_1).f_words)), )) {
let mut i_3 = item1;
{
{ let a3 = i_3; let a4 = at_0599444((&((*self_1).f_words)), i_3, ); write_0782452((&mut words_2), a3, a4, ) }
};
}
Nozomi_Core_Table_1 { f_words: words_2, f_seed: ((*self_1).f_seed), f_last_group: ((*self_1).f_last_group), }
}
}

fn drop_0935294(mut self_1: &'_ mut Block_785648, ) -> () {
{
nz::free(((*self_1).f_start.as_ptr()), ((*self_1).f_size), )
}
}

fn new_0940196(mut size_1: usize, ) -> Block_778376 {
Block_778376 { f_start: nz::alloc::<Nozomi_Core_Map_Entry_119772>(size_1, ), f_size: size_1, }
}

fn new_0956333() -> Nozomi_Core_Entries_516439 {
Nozomi_Core_Entries_516439 { f_block: new_0940196(0_usize, ), f_end: 0_usize, f_table: none_0274647(), }
}

fn new_0642238() -> Nozomi_Core_Map_399575 {
Nozomi_Core_Map_399575 { f_entries: new_0956333().into(), }
}

fn hash_0953235(mut self_1: &'_ Nozomi_Core_Map_399575, mut key_2: nz::Str<'_>, ) -> u64 {
{
(if has_table_0412531(self_1, ) { nz::hash(&nz::Str(&*key_2.0), nz::int_from::<u64>(((((*self_1).f_entries).f_table).f_seed), "std/core/map.nz:29:48"), ) } else { 0_u64 })
}
}

fn has_table_0412531(mut self_1: &'_ Nozomi_Core_Map_399575, ) -> bool {
has_table_0748798((&((*self_1).f_entries)), )
}

fn find_number_in_few_075039(mut self_1: &'_ Nozomi_Core_Map_399575, mut key_2: nz::Str<'_>, ) -> Option<usize> {
{
let mut found_3: usize = (((*self_1).f_entries).f_end);
'loop2: for item1 in 0_usize..(nz::int_min((((*self_1).f_entries).f_end), 8_usize, )) {
let mut place_4 = item1;
{
(if (nz::lend(&((*at_060857((&((*self_1).f_entries)), place_4, )).f_key)) == nz::Str(&*key_2.0)) { {
let new3 = place_4;
found_3 = new3;

} })
};
}
(if (*(&found_3) == *(&(((*self_1).f_entries).f_end))) { <Option<usize>>::None } else { <Option<usize>>::Some(found_3, ) })
}
}

fn find_in_few_075038(mut self_1: &'_ Nozomi_Core_Map_399575, mut key_2: nz::Str<'_>, ) -> Option<usize> {
{
'loop2: for item1 in 0_usize..(((*self_1).f_entries).f_end) {
let mut place_3 = item1;
{
(if (nz::lend(&((*at_060857((&((*self_1).f_entries)), place_3, )).f_key)) == nz::Str(&*key_2.0)) { return <Option<usize>>::Some(place_3, ) });

};
}
<Option<usize>>::None
}
}

fn Nozomi_Core_Eight_equal_01(mut bytes_1: u64, mut byte_2: u64, ) -> u64 {
{
let mut difference_3: u64 = (bytes_1 ^ nz::Num::mul(byte_2, 72340172838076673_u64, "std/core/eight.nz:10:28"));
((nz::Int::wrap_sub(difference_3, 72340172838076673_u64, "std/core/eight.nz:12:3") & (!difference_3)) & 9259542123273814144_u64)
}
}

fn Nozomi_Core_Eight_without_first_01(mut answer_1: u64, ) -> u64 {
(answer_1 & nz::Num::sub(answer_1, 1_u64, "std/core/eight.nz:22:45"))
}

fn find_0252252(mut self_1: &'_ Nozomi_Core_Map_399575, mut key_2: nz::Str<'_>, mut hash_3: u64, ) -> Option<usize> {
{
let mut table_4: &Nozomi_Core_Table_1 = (&(((*self_1).f_entries).f_table));
let mut tag_5: u64 = Nozomi_Core_Map_tag_of_01(hash_3, );
{
let mut last_6: usize = last_0274647(table_4, );
let mut group_7: usize = (nz::int_from::<usize>(hash_3, "std/core/map.nz:69:23") & last_6);
let mut step_8: usize = 0_usize;
'loop1: loop {
{
let mut tags_9: u64 = tags_0274647(table_4, group_7, );
let mut same_10: u64 = Nozomi_Core_Eight_equal_01(tags_9, tag_5, );
'loop2: while (*(&same_10) != *(&0_u64)) {
{
let mut slot_11: usize = nz::Int::wrap_add(nz::Int::wrap_mul(group_7, 8_usize, "std/core/map.nz:79:22"), Nozomi_Core_Eight_first_01(same_10, ), "std/core/map.nz:79:22");
(if (nz::lend(&((*at_060857((&((*self_1).f_entries)), place_0274647(table_4, slot_11, ), )).f_key)) == nz::Str(&*key_2.0)) { return <Option<usize>>::Some(slot_11, ) });
let new3 = Nozomi_Core_Eight_without_first_01(same_10, );
same_10 = new3;

};
}
(if (*(&free_in_0274647(tags_9, )) != *(&0_u64)) { break 'loop1 });
let new4 = nz::Int::wrap_add(step_8, 1_usize, "std/core/map.nz:84:16");
step_8 = new4;
let new5 = (nz::Int::wrap_add(group_7, step_8, "std/core/map.nz:85:17") & last_6);
group_7 = new5;

};
}

};
<Option<usize>>::None
}
}

fn place_0274647(mut self_1: &'_ Nozomi_Core_Table_1, mut slot_2: usize, ) -> usize {
nz::int_from::<usize>(nz::ptr_read(place_at_0274647(self_1, slot_2, ), ), "std/core/table.nz:58:50")
}

fn place_of_0252253(mut self_1: &'_ Nozomi_Core_Map_399575, mut key_2: nz::Str<'_>, mut hash_3: u64, ) -> Option<usize> {
{
(if (!has_table_0412531(self_1, )) { return find_in_few_075038(self_1, nz::Str(&*key_2.0), ) });
let mut slot_6: usize = 'm1: { let mut on2 = find_0252252(self_1, nz::Str(&*key_2.0), hash_3, );
match (&on2) {
Some(_) => {
let Some(b3) = on2 else { unreachable!() };
let mut value_4_ = b3;
break 'm1 value_4_;
}
None => {
break 'm1 return <Option<usize>>::None;
}
_ => unreachable!()
} };
<Option<usize>>::Some(place_0274647((&(((*self_1).f_entries).f_table)), slot_6, ), )
}
}

fn is_full_0748798(mut self_1: &'_ Nozomi_Core_Entries_516439, ) -> bool {
(*(&((*self_1).f_end)) == *(&len_0467610((&((*self_1).f_block)), )))
}

fn bits_of_0274647(mut self_1: &'_ Nozomi_Core_Table_1, mut entry_2: usize, ) -> usize {
nz::Fits::add(nz::Fits::add(Nozomi_Core_Table_gaps_at_01(nz::Fits::add(last_0274647(self_1, ), 1_usize, "std/core/table.nz:76:61"), ), 1_usize, "std/core/table.nz:76:53"), nz::Num::div(entry_2, 64_usize, "std/core/table.nz:76:83"), "std/core/table.nz:76:53")
}

fn is_gap_0274647(mut self_1: &'_ Nozomi_Core_Table_1, mut entry_2: usize, ) -> bool {
{
{
((*(&gaps_0274647(self_1, )) > *(&0_u64)) && (*(&nz::Num::rem(nz::Fits::shr(at_0599444((&((*self_1).f_words)), bits_of_0274647(self_1, entry_2, ), ), nz::int_from::<u64>(nz::Num::rem(entry_2, 64_usize, "std/core/table.nz:80:73"), "std/core/table.nz:80:64"), "std/core/table.nz:80:24"), 2_u64, "std/core/table.nz:80:24")) == *(&1_u64)))
}
}
}

fn is_gap_0277642(mut self_1: &'_ Nozomi_Core_Entries_516439, mut i_2: usize, ) -> bool {
(has_table_0748798(self_1, ) && is_gap_0274647((&((*self_1).f_table)), i_2, ))
}

fn shift_0354298(mut self_1: &'_ mut Block_778376, mut source_2: usize, mut target_3: usize, mut count_4: usize, ) -> () {
{
(if cfg!(debug_assertions) { nz::debug_check(((*(&nz::Num::add(source_2, count_4, "std/block.nz:42:29")) <= *(&((*self_1).f_size))) && (*(&nz::Num::add(target_3, count_4, "std/block.nz:42:60")) <= *(&((*self_1).f_size)))), "std/block.nz:42:5") });
nz::ptr_copy_from(nz::ptr_add(((*self_1).f_start.cast_mut()), target_3, ), nz::ptr_add(((*self_1).f_start.cast_mut()), source_2, ), count_4, )
}
}

fn close_gaps_0604301(mut self_1: &'_ mut Nozomi_Core_Entries_516439, ) -> () {
{
let mut end_2: usize = 0_usize;
'loop2: for item1 in 0_usize..((*self_1).f_end) {
let mut i_3 = item1;
{
(if (!is_gap_0277642((&(*self_1)), i_3, )) { {
shift_0354298((&mut ((*self_1).f_block)), i_3, end_2, 1_usize, );
let by3 = 1_usize;
match &mut end_2 { place4 => *place4 = nz::Fits::add(*place4, by3, "std/core/entries.nz:65:9") };

} })
};
}
let new5 = end_2;
((*self_1).f_end) = new5;

}
}

fn len_0467610(mut self_1: &'_ Block_778376, ) -> usize {
((*self_1).f_size)
}

fn resize_0205590(mut self_1: &'_ mut Block_778376, mut size_2: usize, ) -> () {
{
let new1 = nz::resize(((*self_1).f_start.cast_mut()), ((*self_1).f_size), size_2, );
((*self_1).f_start) = new1;
let new2 = size_2;
((*self_1).f_size) = new2;

}
}

fn resize_0220581(mut self_1: &'_ mut Nozomi_Core_Entries_516439, mut size_2: usize, ) -> () {
{
(if (*(&gaps_0336254((&(*self_1)), )) > *(&0_usize)) { close_gaps_0604301((&mut (*self_1)), ) });
(if (*(&size_2) != *(&len_0467610((&((*self_1).f_block)), ))) { resize_0205590((&mut ((*self_1).f_block)), size_2, ) })
}
}

fn len_0789937(mut self_1: &'_ Block_785648, ) -> usize {
((*self_1).f_size)
}

fn is_none_0274647(mut self_1: &'_ Nozomi_Core_Table_1, ) -> bool {
(*(&len_0789937((&((*self_1).f_words)), )) == *(&0_usize))
}

fn none_0274647() -> Nozomi_Core_Table_1 {
Nozomi_Core_Table_1 { f_words: new_0200207(0_usize, ), f_seed: 0_u32, f_last_group: 0_u32, }
}

fn new_0200207(mut size_1: usize, ) -> Block_785648 {
Block_785648 { f_start: nz::start_of(nz::alloc::<u64>(size_1, )), f_size: size_1, }
}

fn new_0274647(mut groups_1: usize, mut seed_2: u32, ) -> Nozomi_Core_Table_1 {
{
let mut size_3: usize = nz::Num::add(nz::Num::add(nz::Num::add(Nozomi_Core_Table_gaps_at_01(groups_1, ), 1_usize, "std/core/table.nz:37:16"), nz::Num::div(nz::Num::mul(groups_1, 6_usize, "std/core/table.nz:37:37"), 64_usize, "std/core/table.nz:37:37"), "std/core/table.nz:37:16"), 1_usize, "std/core/table.nz:37:16");
let mut words_4: Block_785648 = new_0200207(size_3, );
'loop2: for item1 in 0_usize..size_3 {
let mut i_5 = item1;
{
{ let a3 = i_5; let a4 = (if (*(&i_5) < *(&groups_1)) { u64::MAX } else { 0_u64 }); write_0782452((&mut words_4), a3, a4, ) }
};
}
Nozomi_Core_Table_1 { f_words: words_4, f_seed: seed_2, f_last_group: nz::int_truncate_from::<u32>(nz::Num::sub(groups_1, 1_usize, "std/core/table.nz:44:55"), "std/core/table.nz:44:37"), }
}
}

fn at_0978484<'p0: 'r, 'in0: 'r, 'r>(mut self_1: &'p0 Block_778376, mut i_2: usize, ) -> &'r Nozomi_Core_Map_Entry_119772 {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:27:5") });
(&(*nz::ptr_place_mut(nz::ptr_add(((*self_1).f_start.cast_mut()), i_2, ), )))
}
}

fn at_060857<'p0: 'r, 'in0: 'r, 'r>(mut self_1: &'p0 Nozomi_Core_Entries_516439, mut i_2: usize, ) -> &'r Nozomi_Core_Map_Entry_119772 {
at_0978484((&((*self_1).f_block)), i_2, )
}

fn make_table_0817527(mut self_1: &'_ mut Nozomi_Core_Map_399575, mut groups_2: usize, mut seed_3: u32, ) -> () {
{
let mut room_4: u32 = nz::result_expect(nz::int_try_from::<u32>(nz::Num::mul(groups_2, 6_usize, "std/core/map.nz:226:30"), ), nz::Str("a Map can't have more than 4 billion entries"), "std/core/map.nz:226:16");
{ let a1 = nz::int_from::<usize>(room_4, "std/core/map.nz:227:25"); resize_0220581((&mut ((*self_1).f_entries)), a1, ) };
let new2 = none_0274647();
(((*self_1).f_entries).f_table) = new2;
let new3 = new_0274647(groups_2, seed_3, );
(((*self_1).f_entries).f_table) = new3;
'loop5: for item4 in 0_u32..(nz::int_truncate_from::<u32>((((*self_1).f_entries).f_end), "std/core/map.nz:232:21")) {
let mut place_5 = item4;
{
let mut hash_6: u64 = hash_0953235((&(*self_1)), nz::lend(&((*at_060857((&((*self_1).f_entries)), nz::int_from::<usize>(place_5, "std/core/map.nz:234:52"), )).f_key)), );
put_0294938((&mut (*self_1)), hash_6, place_5, )
};
}

}
}

fn has_table_0748798(mut self_1: &'_ Nozomi_Core_Entries_516439, ) -> bool {
(!is_none_0274647((&((*self_1).f_table)), ))
}

fn Nozomi_Core_Table_gaps_at_01(mut groups_1: usize, ) -> usize {
nz::Num::mul(groups_1, 5_usize, "std/core/table.nz:31:31")
}

fn gaps_0274647(mut self_1: &'_ Nozomi_Core_Table_1, ) -> u64 {
at_0599444((&((*self_1).f_words)), Nozomi_Core_Table_gaps_at_01(nz::Fits::add(last_0274647(self_1, ), 1_usize, "std/core/table.nz:75:64"), ), )
}

fn gaps_0336254(mut self_1: &'_ Nozomi_Core_Entries_516439, ) -> usize {
(if has_table_0748798(self_1, ) { nz::int_truncate_from::<usize>(gaps_0274647((&((*self_1).f_table)), ), "std/core/entries.nz:18:43") } else { 0_usize })
}

fn make_room_0925156(mut self_1: &'_ mut Nozomi_Core_Map_399575, ) -> () {
{
(if (*(&(((*self_1).f_entries).f_end)) < *(&8_usize)) { return { let a1 = nz::int_min(nz::int_max(nz::Num::mul((((*self_1).f_entries).f_end), 2_usize, "std/core/map.nz:220:33"), 4_usize, ), 8_usize, ); resize_0220581((&mut ((*self_1).f_entries)), a1, ) } });
let mut table_2: &Nozomi_Core_Table_1 = (&(((*self_1).f_entries).f_table));
let mut let2 = (if is_none_0274647(table_2, ) { (0_usize, nz::entropy(), ) } else { (nz::Fits::add(last_0274647(table_2, ), 1_usize, "std/core/map.nz:222:78"), ((*table_2).f_seed), ) });
let (b3, b4,) = let2;
let mut groups_3 = b3;
let mut seed_4 = b4;
{ let a5 = (if (*(&nz::Num::mul(gaps_0336254((&((*self_1).f_entries)), ), 4_usize, "std/core/map.nz:223:25")) > *(&(((*self_1).f_entries).f_end))) { groups_3 } else { nz::int_max(nz::Fits::mul(groups_3, 2_usize, "std/core/map.nz:223:83"), 2_usize, ) }); let a6 = seed_4; make_table_0817527((&mut (*self_1)), a5, a6, ) }
}
}

fn last_0274647(mut self_1: &'_ Nozomi_Core_Table_1, ) -> usize {
nz::int_from::<usize>(((*self_1).f_last_group), "std/core/table.nz:47:20")
}

fn Nozomi_Core_Eight_from_0xc0_01(mut bytes_1: u64, ) -> u64 {
((bytes_1 & nz::Int::wrap_mul(bytes_1, 2_u64, "std/core/eight.nz:15:45")) & 9259542123273814144_u64)
}

fn free_in_0274647(mut tags_1: u64, ) -> u64 {
Nozomi_Core_Eight_from_0xc0_01(tags_1, )
}

fn at_0599444(mut self_1: &'_ Block_785648, mut i_2: usize, ) -> u64 {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:27:5") });
(*(&(*nz::ptr_place_mut(nz::ptr_add(((*self_1).f_start.as_ptr()), i_2, ), ))))
}
}

fn tags_0274647(mut self_1: &'_ Nozomi_Core_Table_1, mut group_2: usize, ) -> u64 {
at_0599444((&((*self_1).f_words)), group_2, )
}

fn write_0782452(mut self_1: &'_ mut Block_785648, mut i_2: usize, mut item_3: u64, ) -> () {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:12:5") });
nz::ptr_write(nz::ptr_add(((*self_1).f_start.as_ptr()), i_2, ), item_3, )
}
}

fn Nozomi_Core_Eight_replace_01(mut bytes_1: u64, mut i_2: usize, mut byte_3: u64, ) -> u64 {
{
let mut shift_4: u64 = nz::int_from::<u64>(nz::Num::mul(i_2, 8_usize, "std/core/eight.nz:41:24"), "std/core/eight.nz:41:15");
((bytes_1 & (!nz::Int::shl(255_u64, shift_4, "std/core/eight.nz:42:14"))) | nz::Int::shl(byte_3, shift_4, "std/core/eight.nz:42:34"))
}
}

fn place_0657302(mut self_1: &'_ Block_785648, mut i_2: usize, ) -> *mut u64 {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:32:5") });
nz::ptr_add(((*self_1).f_start.as_ptr()), i_2, )
}
}

fn place_at_0274647(mut self_1: &'_ Nozomi_Core_Table_1, mut slot_2: usize, ) -> *mut u32 {
{
nz::ptr_add(nz::ptr_cast(place_0657302((&((*self_1).f_words)), nz::Int::wrap_add(last_0274647(self_1, ), 1_usize, "std/core/table.nz:57:47"), ), ), slot_2, )
}
}

fn occupy_0274647(mut self_1: &'_ mut Nozomi_Core_Table_1, mut group_2: usize, mut tag_3: u64, mut place_4: u32, ) -> () {
{
{
let mut tags_5: u64 = tags_0274647((&(*self_1)), group_2, );
let mut i_6: usize = Nozomi_Core_Eight_first_01(free_in_0274647(tags_5, ), );
{ let a1 = group_2; let a2 = Nozomi_Core_Eight_replace_01(tags_5, i_6, tag_3, ); write_0782452((&mut ((*self_1).f_words)), a1, a2, ) };
nz::ptr_write(place_at_0274647((&(*self_1)), nz::Int::wrap_add(nz::Int::wrap_mul(group_2, 8_usize, "std/core/table.nz:66:23"), i_6, "std/core/table.nz:66:22"), ), place_4, )
}
}
}

fn Nozomi_Core_Map_tag_of_01(mut hash_1: u64, ) -> u64 {
nz::Int::shr(hash_1, 57_u64, "std/core/map.nz:18:32")
}

fn put_0294938(mut self_1: &'_ mut Nozomi_Core_Map_399575, mut hash_2: u64, mut place_3: u32, ) -> () {
{
let mut table_4: &mut Nozomi_Core_Table_1 = (&mut (((*self_1).f_entries).f_table));
{
let mut last_5: usize = last_0274647((&(*table_4)), );
let mut group_6: usize = (nz::int_from::<usize>(hash_2, "std/core/map.nz:176:23") & last_5);
let mut step_7: usize = 0_usize;
'loop1: while (*(&free_in_0274647(tags_0274647((&(*table_4)), group_6, ), )) == *(&0_u64)) {
{
let new2 = nz::Int::wrap_add(step_7, 1_usize, "std/core/map.nz:180:16");
step_7 = new2;
let new3 = (nz::Int::wrap_add(group_6, step_7, "std/core/map.nz:181:17") & last_5);
group_6 = new3;

};
}
{ let a4 = group_6; let a5 = Nozomi_Core_Map_tag_of_01(hash_2, ); let a6 = place_3; occupy_0274647((&mut (*table_4)), a4, a5, a6, ) }
}
}
}

fn write_0709140(mut self_1: &'_ mut Block_778376, mut i_2: usize, mut item_3: Nozomi_Core_Map_Entry_119772, ) -> () {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:12:5") });
nz::ptr_write(nz::ptr_add(((*self_1).f_start.cast_mut()), i_2, ), item_3, )
}
}

fn push_0869404(mut self_1: &'_ mut Nozomi_Core_Entries_516439, mut item_2: Nozomi_Core_Map_Entry_119772, ) -> () {
{
{ let a1 = ((*self_1).f_end); let a2 = item_2; write_0709140((&mut ((*self_1).f_block)), a1, a2, ) };
let by3 = 1_usize;
match &mut ((*self_1).f_end) { place4 => *place4 = nz::Num::add(*place4, by3, "std/core/entries.nz:28:5") };

}
}

fn add_0580622(mut self_1: &'_ mut Nozomi_Core_Map_399575, mut hash_2: u64, mut key_3: String, mut value_4: u64, ) -> usize {
{
let mut hash_5: u64 = hash_2;
(if is_full_0748798((&((*self_1).f_entries)), ) { {
make_room_0925156((&mut (*self_1)), );
let new1 = hash_0953235((&(*self_1)), nz::lend(&key_3), );
hash_5 = new1;

} });
let mut place_6: usize = (((*self_1).f_entries).f_end);
(if has_table_0412531((&(*self_1)), ) { { let a2 = hash_5; let a3 = nz::int_truncate_from::<u32>(place_6, "std/core/map.nz:164:42"); put_0294938((&mut (*self_1)), a2, a3, ) } });
{ let a4 = Nozomi_Core_Map_Entry_119772 { f_key: key_3, f_value: value_4, }; push_0869404((&mut ((*self_1).f_entries)), a4, ) };
place_6
}
}

fn at_mut_0978484<'p0: 'r, 'in0: 'r, 'r>(mut self_1: &'p0 mut Block_778376, mut i_2: usize, ) -> &'r mut Nozomi_Core_Map_Entry_119772 {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:37:5") });
(&mut (*nz::ptr_place_mut(nz::ptr_add(((*self_1).f_start.cast_mut()), i_2, ), )))
}
}

fn at_mut_060857<'p0: 'r, 'in0: 'r, 'r>(mut self_1: &'p0 mut Nozomi_Core_Entries_516439, mut i_2: usize, ) -> &'r mut Nozomi_Core_Map_Entry_119772 {
at_mut_0978484((&mut ((*self_1).f_block)), i_2, )
}

fn value_at_0730464<'p0: 'r, 'in0: 'r, 'r>(mut self_1: &'p0 mut Nozomi_Core_Map_399575, mut place_2: usize, ) -> &'r mut u64 {
(&mut ((*at_mut_060857((&mut ((*self_1).f_entries)), place_2, )).f_value))
}

fn entry_0697281<'p0: 'r, 'in0: 'r, 'r>(mut self_1: &'p0 mut Nozomi_Core_Map_399575, mut key_2: nz::Str<'_>, mut start_3: u64, mut is_number_4: bool, ) -> &'r mut u64 {
{
let mut hash_5: u64 = hash_0953235((&(*self_1)), nz::Str(&*key_2.0), );
let mut few_numbers_6: bool = (is_number_4 && (!has_table_0412531((&(*self_1)), )));
let mut found_7: Option<usize> = (if few_numbers_6 { find_number_in_few_075039((&(*self_1)), nz::Str(&*key_2.0), ) } else { place_of_0252253((&(*self_1)), nz::Str(&*key_2.0), hash_5, ) });
let mut place_10: usize = 'm1: { let mut on2 = found_7;
match (&on2) {
Some(_) => {
let Some(b3) = on2 else { unreachable!() };
let mut place_9 = b3;
break 'm1 place_9;
}
None => {
break 'm1 { let a4 = hash_5; let a5 = (nz::Str(&*key_2.0)).own(); let a6 = start_3; add_0580622((&mut (*self_1)), a4, a5, a6, ) };
}
_ => unreachable!()
} };
value_at_0730464((&mut (*self_1)), place_10, )
}
}

fn string_with_capacity(mut size_1: usize, ) -> String {
String { f_utf8: vector_with_capacity(size_1, ), }
}

fn string_len(mut self_1: nz::Str<'_>, ) -> usize {
vector_len(self_1.bytes(), )
}

fn string_push_str(mut self_1: &'_ mut String, mut text_2: nz::Str<'_>, ) -> () {
{ let a1 = nz::Str(&*text_2.0); let a2 = 0_usize; let a3 = string_len(text_2, ); string_push_part((&mut (*self_1)), a1, a2, a3, ) }
}

#[inline(always)]
fn string_push(mut self_1: &'_ mut String, mut c_2: char, ) -> () {
{
let mut code_3: u32 = nz::int_from::<u32>(c_2, "std/core/string.nz:61:16");
(if (*(&code_3) < *(&128_u32)) { {
(if (*(&string_len(nz::lend(&(*self_1)), )) >= *(&(((*self_1).f_utf8).f_block.f_size))) { nz::vector_grow((&mut ((*self_1).f_utf8)), 1_usize, "std/core/string.nz:64:46") });
{ let a1 = nz::int_truncate_from::<u8>(code_3, "std/core/string.nz:66:34"); vector_fill_next((&mut ((*self_1).f_utf8)), a1, ) }
} } else { {
string_push_wide((&mut (*self_1)), code_3, )
} })
}
}

fn later_02(mut bits_1: u32, ) -> u8 {
(nz::int_truncate_from::<u8>((bits_1 & 63_u32), "std/core/string.nz:73:29") | 128_u8)
}

#[inline(always)]
fn string_push_wide(mut self_1: &'_ mut String, mut code_2: u32, ) -> () {
{
(if (*(&nz::Fits::add(string_len(nz::lend(&(*self_1)), ), 4_usize, "std/core/string.nz:74:8")) > *(&(((*self_1).f_utf8).f_block.f_size))) { nz::vector_grow((&mut ((*self_1).f_utf8)), 4_usize, "std/core/string.nz:74:47") });
{
(if (*(&code_2) < *(&2048_u32)) { {
{ let a1 = (nz::int_truncate_from::<u8>(nz::Int::shr(code_2, 6_u32, "std/core/string.nz:79:47"), "std/core/string.nz:79:30") | 192_u8); vector_fill_next((&mut ((*self_1).f_utf8)), a1, ) }
} } else { (if (*(&code_2) < *(&65536_u32)) { {
{ let a2 = (nz::int_truncate_from::<u8>(nz::Int::shr(code_2, 12_u32, "std/core/string.nz:81:47"), "std/core/string.nz:81:30") | 224_u8); vector_fill_next((&mut ((*self_1).f_utf8)), a2, ) };
{ let a3 = later_02(nz::Int::shr(code_2, 6_u32, "std/core/string.nz:82:36"), ); vector_fill_next((&mut ((*self_1).f_utf8)), a3, ) }
} } else { {
{ let a4 = (nz::int_truncate_from::<u8>(nz::Int::shr(code_2, 18_u32, "std/core/string.nz:84:47"), "std/core/string.nz:84:30") | 240_u8); vector_fill_next((&mut ((*self_1).f_utf8)), a4, ) };
{ let a5 = later_02(nz::Int::shr(code_2, 12_u32, "std/core/string.nz:85:36"), ); vector_fill_next((&mut ((*self_1).f_utf8)), a5, ) };
{ let a6 = later_02(nz::Int::shr(code_2, 6_u32, "std/core/string.nz:86:36"), ); vector_fill_next((&mut ((*self_1).f_utf8)), a6, ) }
} }) });
{ let a7 = later_02(code_2, ); vector_fill_next((&mut ((*self_1).f_utf8)), a7, ) }
}
}
}

fn Nozomi_Core_Eight_first_01(mut answer_1: u64, ) -> usize {
nz::int_from::<usize>(nz::Num::div(nz::trailing_zeros(answer_1, ), 8_u32, "std/core/eight.nz:21:46"), "std/core/eight.nz:21:35")
}

fn string_push_part(mut self_1: &'_ mut String, mut text_2: nz::Str<'_>, mut start_3: usize, mut end_4: usize, ) -> () {
{
let mut size_5: usize = nz::Num::sub(end_4, start_3, "std/core/string.nz:436:16");
(if (*(&nz::Num::add(string_len(nz::lend(&(*self_1)), ), size_5, "std/core/string.nz:437:8")) > *(&(((*self_1).f_utf8).f_block.f_size))) { nz::vector_grow((&mut ((*self_1).f_utf8)), size_5, "std/core/string.nz:437:50") });
{ let a1 = text_2.bytes(); let a2 = start_3; let a3 = end_4; nz::vector_append((&mut ((*self_1).f_utf8)), a1, a2, a3, "std/core/string.nz:438:5") }
}
}

fn string_clone(mut self_1: nz::Str<'_>, ) -> String {
{
let mut copy_2: String = string_with_capacity(string_len(self_1, ), );
{ let a1 = self_1.bytes(); let a2 = 0_usize; let a3 = string_len(self_1, ); nz::vector_append((&mut (copy_2.f_utf8)), a1, a2, a3, "std/core/string.nz:453:5") };
copy_2
}
}

fn string_drop(mut self_1: &'_ mut String, ) -> () {
vector_forget_items((&mut ((*self_1).f_utf8)), )
}

fn vector_new<T>() -> Vector<T> {
vector_with_capacity(0_usize, )
}

fn vector_with_capacity<T>(mut size_1: usize, ) -> Vector<T> {
Vector { f_block: new_0783555(size_1, ), f_count: 0_usize, items: std::marker::PhantomData }
}

fn vector_len<T>(mut self_1: nz::List<'_, T>, ) -> usize {
(nz::List(&*self_1.0).0).len()
}

fn vector_push<T>(mut self_1: &'_ mut Vector<T>, mut item_2: T, ) -> () {
{
(if (*(&((*self_1).f_count)) == *(&len_0870869((&((*self_1).f_block)), ))) { { let a1 = Nozomi_Core_Vector_next_size_01(((*self_1).f_count), nz::Num::add(((*self_1).f_count), 1_usize, "std/core/vector.nz:21:82"), ); resize_0493508((&mut ((*self_1).f_block)), a1, ) } });
{ let a2 = ((*self_1).f_count); let a3 = item_2; write_0993671((&mut ((*self_1).f_block)), a2, a3, ) };
let new4 = nz::Int::wrap_add(((*self_1).f_count), 1_usize, "std/core/vector.nz:25:18");
((*self_1).f_count) = new4;

}
}

fn Nozomi_Core_Vector_next_size_01(mut size_1: usize, mut needed_2: usize, ) -> usize {
nz::int_max(nz::int_max(needed_2, nz::Num::mul(size_1, 2_usize, "std/core/vector.nz:5:66"), ), 4_usize, )
}

fn vector_reserve<T>(mut self_1: &'_ mut Vector<T>, mut more_2: usize, ) -> () {
{
let mut needed_3: usize = nz::Num::add(((*self_1).f_count), more_2, "std/core/vector.nz:29:18");
(if (*(&needed_3) <= *(&len_0870869((&((*self_1).f_block)), ))) { return () });
(if cfg!(debug_assertions) { nz::debug_check((*(&((*self_1).f_count)) <= *(&len_0870869((&((*self_1).f_block)), ))), "std/core/vector.nz:32:5") });
{ let a1 = Nozomi_Core_Vector_next_size_01(len_0870869((&((*self_1).f_block)), ), needed_3, ); resize_0493508((&mut ((*self_1).f_block)), a1, ) }
}
}

fn resize_0493508<T>(mut self_1: &'_ mut Block<T>, mut size_2: usize, ) -> () {
{
let new1 = nz::resize(((*self_1).f_start.as_ptr()), ((*self_1).f_size), size_2, );
((*self_1).f_start) = nz::start_of(new1);
let new2 = size_2;
((*self_1).f_size) = new2;

}
}

fn slots_0823911<T>(mut self_1: &'_ Block<T>, ) -> *mut T {
((*self_1).f_start.as_ptr())
}

fn vector_at<'p0: 'r, 'in0: 'r, 'r, T>(mut self_1: nz::List<'p0, T>, mut i_2: usize, ) -> &'r T {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&(nz::List(&*self_1.0).0).len())), "std/core/vector.nz:52:5") });
(&(*nz::ptr_place_mut(nz::ptr_add(slots_0823911((&((*self_1.whole()).f_block)), ), i_2, ), )))
}
}

fn vector_reverse<T>(mut self_1: &'_ mut Vector<T>, ) -> () {
{
'loop2: for item1 in 0_usize..(nz::Num::div(((*self_1).f_count), 2_usize, "std/core/vector.nz:80:17")) {
let mut i_2 = item1;
{
{ let a3 = i_2; let a4 = nz::Num::sub(nz::Num::sub(((*self_1).f_count), 1_usize, "std/core/vector.nz:82:27"), i_2, "std/core/vector.nz:82:26"); vector_swap((&mut (*self_1)), a3, a4, ) }
};
}

}
}

fn vector_swap<T>(mut self_1: &'_ mut Vector<T>, mut i_2: usize, mut j_3: usize, ) -> () {
{
{
let mut let1 = (take_0653420((&mut ((*self_1).f_block)), i_2, ), take_0653420((&mut ((*self_1).f_block)), j_3, ), );
let (b2, b3,) = let1;
let mut a_4 = b2;
let mut b_5 = b3;
write_0993671((&mut ((*self_1).f_block)), i_2, b_5, );
write_0993671((&mut ((*self_1).f_block)), j_3, a_4, )
}
}
}

fn vector_extend<T>(mut self_1: &'_ mut Vector<T>, mut more_2: &'_ mut Vector<T>, ) -> () {
{ let a1 = 0_usize; let a2 = (&mut (*self_1)); vector_move_end((&mut (*more_2)), a1, a2, ) }
}

fn vector_move_end<T>(mut self_1: &'_ mut Vector<T>, mut start_2: usize, mut to_3: &'_ mut Vector<T>, ) -> () {
{
{ let a1 = nz::Num::sub(((*self_1).f_count), start_2, "std/core/vector.nz:102:16"); vector_reserve((&mut (*to_3)), a1, ) };
'loop3: for item2 in start_2..((*self_1).f_count) {
let mut i_4 = item2;
{
{ let a4 = ((*to_3).f_count); let a5 = take_0653420((&mut ((*self_1).f_block)), i_4, ); write_0993671((&mut ((*to_3).f_block)), a4, a5, ) };
let by6 = 1_usize;
match &mut ((*to_3).f_count) { place7 => *place7 = nz::Num::add(*place7, by6, "std/core/vector.nz:108:7") };

};
}
let new8 = start_2;
((*self_1).f_count) = new8;

}
}

fn vector_items<T>(mut self_1: &'_ mut Vector<T>, ) -> Items<T> {
{
let mut end_2: usize = ((*self_1).f_count);
let new1 = 0_usize;
((*self_1).f_count) = new1;
Items { f_block: { let a2 = new_0783555(0_usize, ); nz::replace((&mut ((*self_1).f_block)), a2, ) }, f_start: 0_usize, f_end: end_2, items: std::marker::PhantomData }
}
}

fn vector_slice<T: Clone>(mut self_1: nz::List<'_, T>, mut start_2: usize, mut end_3: usize, ) -> Vector<T> {
{
let mut part_4: Vector<T> = vector_with_capacity(nz::Num::sub(end_3, start_2, "std/core/vector.nz:132:39"), );
'loop2: for item1 in start_2..end_3 {
let mut i_5 = item1;
{
{ let a3 = nz::Num::sub(i_5, start_2, "std/core/vector.nz:136:31"); let a4 = nz::clone((&(*vector_at(self_1, i_5, ))), ); write_0993671((&mut (part_4.f_block)), a3, a4, ) }
};
}
let new5 = nz::Num::sub(end_3, start_2, "std/core/vector.nz:138:18");
(part_4.f_count) = new5;
part_4
}
}

fn copy_from_0741838<T>(mut self_1: &'_ mut Block<T>, mut items_2: *mut T, mut target_3: usize, mut count_4: usize, ) -> () {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&nz::Num::add(target_3, count_4, "std/block.nz:47:29")) <= *(&((*self_1).f_size))), "std/block.nz:47:5") });
nz::ptr_copy_from(nz::ptr_add(((*self_1).f_start.as_ptr()), target_3, ), items_2, count_4, )
}
}

fn vector_append<T: Copy>(mut self_1: &'_ mut Vector<T>, mut items_2: *mut T, mut count_3: usize, ) -> () {
{
vector_reserve((&mut (*self_1)), count_3, );
{ let a1 = items_2; let a2 = ((*self_1).f_count); let a3 = count_3; copy_from_0741838((&mut ((*self_1).f_block)), a1, a2, a3, ) };
let by4 = count_3;
match &mut ((*self_1).f_count) { place5 => *place5 = nz::Num::add(*place5, by4, "std/core/vector.nz:147:5") };

}
}

fn len_0870869<T>(mut self_1: &'_ Block<T>, ) -> usize {
((*self_1).f_size)
}

fn vector_fill_next<T: Copy>(mut self_1: &'_ mut Vector<T>, mut item_2: T, ) -> () {
{
let mut at_3: usize = ((*self_1).f_count);
(if cfg!(debug_assertions) { nz::debug_check((*(&at_3) < *(&len_0870869((&((*self_1).f_block)), ))), "std/core/vector.nz:160:5") });
write_0993671((&mut ((*self_1).f_block)), at_3, item_2, );
let new1 = nz::Fits::add(at_3, 1_usize, "std/core/vector.nz:163:18");
((*self_1).f_count) = new1;

}
}

fn vector_forget_items<T: Copy>(mut self_1: &'_ mut Vector<T>, ) -> () {
{
let new1 = 0_usize;
((*self_1).f_count) = new1;

}
}

fn vector_clone<T: Clone>(mut self_1: nz::List<'_, T>, ) -> Vector<T> {
vector_slice(self_1, 0_usize, (nz::List(&*self_1.0).0).len(), )
}

fn vector_drop<T>(mut self_1: &'_ mut Vector<T>, ) -> () {
{
'loop2: for item1 in 0_usize..((*self_1).f_count) {
let mut i_2 = item1;
{
drop_at_0493508((&mut ((*self_1).f_block)), i_2, )
};
}

}
}

fn items_next<T>(mut self_1: &'_ mut Items<T>, ) -> Option<T> {
{
(if (*(&((*self_1).f_start)) == *(&((*self_1).f_end))) { return <Option<T>>::None });
let by1 = 1_usize;
match &mut ((*self_1).f_start) { place2 => *place2 = nz::Num::add(*place2, by1, "std/core/vector.nz:259:5") };
<Option<T>>::Some({ let a3 = nz::Fits::sub(((*self_1).f_start), 1_usize, "std/core/vector.nz:261:34"); take_0653420((&mut ((*self_1).f_block)), a3, ) }, )
}
}

fn take_0653420<T>(mut self_1: &'_ mut Block<T>, mut i_2: usize, ) -> T {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:17:5") });
nz::ptr_read(nz::ptr_add(((*self_1).f_start.as_ptr()), i_2, ), )
}
}

fn items_next_back<T>(mut self_1: &'_ mut Items<T>, ) -> Option<T> {
{
(if (*(&((*self_1).f_start)) == *(&((*self_1).f_end))) { return <Option<T>>::None });
let by1 = 1_usize;
match &mut ((*self_1).f_end) { place2 => *place2 = nz::Num::sub(*place2, by1, "std/core/vector.nz:265:5") };
<Option<T>>::Some({ let a3 = ((*self_1).f_end); take_0653420((&mut ((*self_1).f_block)), a3, ) }, )
}
}

fn drop_at_0493508<T>(mut self_1: &'_ mut Block<T>, mut i_2: usize, ) -> () {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:22:5") });
nz::ptr_drop_in_place(nz::ptr_add(((*self_1).f_start.as_ptr()), i_2, ), )
}
}

fn items_drop<T>(mut self_1: &'_ mut Items<T>, ) -> () {
{
'loop2: for item1 in ((*self_1).f_start)..((*self_1).f_end) {
let mut i_2 = item1;
{
drop_at_0493508((&mut ((*self_1).f_block)), i_2, )
};
}

}
}

fn new_0783555<T>(mut size_1: usize, ) -> Block<T> {
Block { f_start: nz::start_of(nz::alloc::<T>(size_1, )), f_size: size_1, items: std::marker::PhantomData }
}

fn at_0653422<'p0: 'r, 'in0: 'r, 'r, T>(mut self_1: &'p0 Block<T>, mut i_2: usize, ) -> &'r T {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:27:5") });
(&(*nz::ptr_place_mut(nz::ptr_add(((*self_1).f_start.as_ptr()), i_2, ), )))
}
}

fn write_0993671<T>(mut self_1: &'_ mut Block<T>, mut i_2: usize, mut item_3: T, ) -> () {
{
(if cfg!(debug_assertions) { nz::debug_check((*(&i_2) < *(&((*self_1).f_size))), "std/block.nz:12:5") });
nz::ptr_write(nz::ptr_add(((*self_1).f_start.as_ptr()), i_2, ), item_3, )
}
}

fn items_clone<T: Clone>(mut self_1: &'_ Items<T>, ) -> Items<T> {
{
let mut rest_2: Block<T> = new_0783555(nz::Num::sub(((*self_1).f_end), ((*self_1).f_start), "std/core/vector.nz:277:30"), );
'loop2: for item1 in ((*self_1).f_start)..((*self_1).f_end) {
let mut i_3 = item1;
{
{ let a3 = nz::Num::sub(i_3, ((*self_1).f_start), "std/core/vector.nz:281:25"); let a4 = nz::clone((&(*at_0653422((&((*self_1).f_block)), i_3, ))), ); write_0993671((&mut rest_2), a3, a4, ) }
};
}
Items { f_block: rest_2, f_start: 0_usize, f_end: nz::Num::sub(((*self_1).f_end), ((*self_1).f_start), "std/core/vector.nz:283:41"), items: std::marker::PhantomData }
}
}

mod nz {
// What the code that `nozomi build` makes needs at run time: traps, text, and
// the Rust stand-ins for the standard library, as `builtins.rs` has them for
// the interpreter. How it ends and prints is in `program.rs`, or in `library.rs`
// for a crate that Rust code uses.

// One in each line: a program only gets those that it needs.
use super::Items;
use super::String;
use super::Vector;
use decimals::digits_of;
use decimals::write_digits;
use decimals::Decimal;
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
    fn bytes(self, is_little: bool) -> Vector<u8>;
    fn narrow(n: i128) -> Option<Self>;
    fn narrow_unsigned(n: u128) -> Option<Self>;
    /// The low bits of `n`.
    fn cut(n: u128) -> Self;
    fn next(self) -> Option<Self>;
    fn skip(self, n: u128) -> Self;
    /// Every number up to `end`.
    fn up_to(self, end: Self) -> impl DoubleEndedIterator<Item = Self> + Rounds + Clone;
    const NAME: &'static str;
}
stops! {
    fn overflow(op: &str, ty: &str, at: &str) {
        let wraps = match op {
            "+" | "-" | "*" => format!("; `{op}%` wraps"),
            "<<" => format!("; `<<%` lets bits fall out"),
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
    fn shl(self, o: Self, at: &str) -> Self;
    fn shr(self, o: Self, at: &str) -> Self;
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
fn is_shift(by: i128, bits: u32, at: &str) {
    if !(0..i128::from(bits)).contains(&by) { trap("a bug in the compiler: this shifts by too much", at) }
}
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
        // These lose bits or shift by too much if a proof is wrong, but none reads other memory.
        #[inline(always)] fn shl(self, o: Self, at: &str) -> Self {
            if cfg!(debug_assertions) && !u32::try_from(o).is_ok_and(|n| self.checked_shl(n).is_some_and(|r| r >> n == self)) {
                trap("a bug in the compiler: this shift loses bits", at)
            }
            self.wrapping_shl(o as u32)
        }
        #[inline(always)] fn shr(self, o: Self, at: &str) -> Self {
            if cfg!(debug_assertions) { is_shift(o as i128, $t::BITS, at) }
            self.wrapping_shr(o as u32)
        }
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
        fn bytes(self, is_little: bool) -> Vector<u8> {
            (if is_little { self.to_le_bytes() } else { self.to_be_bytes() }).into_iter().collect()
        }
        fn narrow(n: i128) -> Option<Self> { n.try_into().ok() }
        fn narrow_unsigned(n: u128) -> Option<Self> { n.try_into().ok() }
        fn cut(n: u128) -> Self { n as $t }
        fn next(self) -> Option<Self> { self.checked_add(1) }
        fn skip(self, n: u128) -> Self { self.wrapping_add(n as $t) }
        fn up_to(self, end: Self) -> impl DoubleEndedIterator<Item = Self> + Rounds + Clone { self..end }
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
            if !self.is_finite() { return out.push_str(if self.is_nan() { "NaN" } else if *self > 0.0 { "inf" } else { "-inf" }) }
            if self.is_sign_negative() { out.push_str("-") }
            if self.fract() == 0.0 && self.abs() < 1e15 {
                decimal(out, self.abs() as u64);
                return out.push_str(".0")
            }
            const SIZE: u32 = $t::MANTISSA_DIGITS - 1;
            let bits = self.to_bits() as u64;
            let (whole, power) = (bits & ((1 << SIZE) - 1), (bits >> SIZE) as i32 & (2 * $t::MAX_EXP - 1));
            // The smallest numbers have no first bit that is left out.
            let first = ((power > 0) as u64) << SIZE;
            float(out, whole | first, power.max(1) - $t::MAX_EXP + 1 - SIZE as i32, whole == 0 && power > 1)
        }
        fn compound(&self) -> bool { *self < 0.0 }
    }
)* } }
#[inline(never)]
fn float(out: &mut String, whole: u64, power: i32, is_near: bool) {
    let number = Decimal::new(whole, power, is_near);
    let (size, room) = number.size();
    write_more(out, size, room, |place| number.write(place))
}
ints!(i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 usize isize);
floats!(f32 f64);

/// Anything `u32.from` or `f64.from` takes.
pub trait Number: Copy {
    fn to_int<T: Int>(self) -> Option<T>;
    fn truncate<T: Int>(self) -> Option<T> { self.to_int() }
    fn text(self) -> std::string::String;
}
macro_rules! numbers { ($($t:ident)*) => { $(
    impl Number for $t {
        fn truncate<T: Int>(self) -> Option<T> { Some(T::cut(self as u128)) }
        fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
        fn text(self) -> std::string::String { self.to_string() }
    }
)* } }
numbers!(i8 i16 i32 i64 i128 u8 u16 u32 u64 usize isize);
macro_rules! float_numbers { ($($t:ident)*) => { $(
    impl Number for $t {
        fn to_int<T: Int>(self) -> Option<T> { self.truncate() }
        fn truncate<T: Int>(self) -> Option<T> {
            // What doesn't fit in 64 bits becomes the nearest number that does, which is too
            // large for a smaller type.
            if size_of::<T>() < 8 { return if self.is_nan() { None } else { T::narrow(i128::from(self as i64)) } }
            let n = self.trunc() as f64;
            // Up to 2^63, which is much faster than with 128 bits.
            if n.abs() < 9223372036854775808.0 { T::narrow(i128::from(n as i64)) }
            else if n >= 0.0 && n < u128::MAX as f64 { T::narrow_unsigned(n as u128) }
            else if n < 0.0 && n >= i128::MIN as f64 { T::narrow(n as i128) }
            else { None }
        }
        fn text(self) -> std::string::String {
            let mut out = String::new();
            self.debug(&mut out);
            out.to_string()
        }
    }
)* } }
float_numbers!(f32 f64);
impl Number for u128 {
    fn truncate<T: Int>(self) -> Option<T> { Some(T::cut(self)) }
    fn to_int<T: Int>(self) -> Option<T> { T::narrow_unsigned(self) }
    fn text(self) -> std::string::String { self.to_string() }
}
impl Number for char {
    fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
    fn text(self) -> std::string::String { (self as u32).to_string() }
}
impl Number for bool {
    fn to_int<T: Int>(self) -> Option<T> { T::narrow(self as i128) }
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
#[inline(always)]
pub fn int_try_from<T: Int>(x: impl Number) -> Result<T, String> {
    match x.to_int() { Some(x) => Ok(x), None => Err(no_fit(x, T::NAME)) }
}
#[cold]
#[inline(never)]
fn no_fit(x: impl Number, name: &str) -> String { format!("{} doesn't fit in {name}", x.text()).into() }
stops! {
    fn misfit(x: impl Number, name: &str, at: &str) {
        trap(&format!("{} doesn't fit in {name}: use `{name}.try_from`", x.text()), at)
    }
}
pub fn int_min<T: Ord>(a: T, b: T) -> T { a.min(b) }
pub fn int_max<T: Ord>(a: T, b: T) -> T { a.max(b) }

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Range<T> { pub start: T, pub end: T }
impl<T: Int> Range<T> {
    pub fn new(start: T, end: T, inclusive: bool, at: &str) -> Self {
        let end = match if inclusive { end.next() } else { Some(end) } {
            Some(end) => end,
            None => trap("this range ends past the largest value of its type: only a `for` loop can go that far", at),
        };

        Range { start, end }
    }
    pub fn iter(self) -> impl DoubleEndedIterator<Item = T> + Rounds + Clone {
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
}
impl<T: std::fmt::Display + ?Sized> RustDisplay for Rusty<'_, T> {
}
pub trait RustDebug {
    fn debugged(&self, name: &str, out: &mut String);
}
impl<T: std::fmt::Debug + ?Sized> RustDebug for Rusty<'_, T> {
    fn debugged(&self, _: &str, out: &mut String) { by_rust(out, format_args!("{:?}", self.0)) }
}
pub trait RustName {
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
impl<T: Show + ?Sized> Show for Box<T> {
    fn debug(&self, out: &mut String) { (**self).debug(out) }
    fn display(&self, out: &mut String) { (**self).display(out) }
    fn compound(&self) -> bool { (**self).compound() }
}
impl Show for () { fn debug(&self, out: &mut String) { out.push_str("()") } }
impl Show for bool { fn debug(&self, out: &mut String) { out.push_str(if *self { "true" } else { "false" }) } }
impl Show for char {
    fn debug(&self, out: &mut String) { by_rust(out, format_args!("{self:?}")) }
    fn display(&self, out: &mut String) { out.push(*self) }
}
impl Show for String {
    fn debug(&self, out: &mut String) { by_rust(out, format_args!("{:?}", &**self)) }
    fn display(&self, out: &mut String) { super::string_push_str(out, Str(self)) }
}
fn list<T: Show>(items: impl Iterator<Item = T>, out: &mut String) {
    for (i, x) in items.enumerate() {
        if i > 0 { out.push_str(", ") }
        x.debug(out);
    }
}
impl<T: Show> Show for Vector<T> {
    fn debug(&self, out: &mut String) { show_list(self.iter(), out) }
}
pub fn show_list<T: Show>(items: impl Iterator<Item = T>, out: &mut String) {
    out.push('[');
    list(items, out);
    out.push(']')
}
/// What `{:?}` shows of a `Map`.
pub fn show_map<K: Show, V: Show>(entries: impl Iterator<Item = (K, V)>, out: &mut String) {
    out.push('{');

    for (i, (k, v)) in entries.enumerate() {
        if i > 0 { out.push_str(", ") }
        k.debug(out);
        out.push_str(": ");
        v.debug(out);
    }

    out.push('}')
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

/// Fills up what is in the text from `start` on, until it has `width` characters.
#[inline(never)]
pub fn pad(out: &mut String, start: usize, align: char, width: usize) {
    let shown = &out[start..];
    let sign = usize::from(align == '0' && shown.starts_with('-'));
    let gap = width.saturating_sub(shown.chars().count());
    let end = out.len();
    (0..gap).for_each(|_| out.push(if align == '0' { '0' } else { ' ' }));
    let left = match align { '<' => 0, '^' => gap / 2, _ => gap };

    // All of it is after the text now, and `left` characters of it have to be before.
    if left > 0 { out.f_utf8[start + sign..end + left].rotate_right(left) }
}
/// Text that Rust writes.
#[inline(never)]
pub fn by_rust(out: &mut String, text: std::fmt::Arguments<'_>) {
    use std::fmt::Write;
    out.write_fmt(text).expect("a `Display` or a `Debug` doesn't fail when there is room")
}

// ---- Map: loops over `std/core/entries.nz`

/// The bits of a table that say which entries are gaps, or nothing if there are none.
/// `std/core/table.nz` says where they are.
pub fn gaps(words: &[u64], last_group: u32) -> &[u64] {
    match words.get((last_group as usize + 1) * 5..) {
        Some([count, bits @ ..]) if *count > 0 => bits,
        _ => &[],
    }
}
/// The places of the entries, without the gaps.
pub fn places(end: usize, gaps: &[u64]) -> impl Iterator<Item = usize> + '_ {
    (0..end).filter(move |i| gaps.is_empty() || gaps[i / 64] >> (i % 64) & 1 == 0)
}
/// Moves the entries out. The memory from `start` on is no longer the caller's.
pub unsafe fn together<T>(start: *mut T, size: usize, end: usize, gaps: &[u64]) -> Items<T> {
    let mut items: Vector<T> = Vector::default();
    (items.f_block.f_start, items.f_block.f_size) = (start_of(start), size);

    for i in places(end, gaps) {
        // SAFETY: the entry is there, and it stays or moves into a gap.
        unsafe { start.add(items.f_count).copy_from(start.add(i), 1) }
        items.f_count += 1;
    }

    items.into_iter()
}

// ---- Vector: what Rust needs to know about `std/core/vector.nz`

impl<T> std::ops::Deref for Vector<T> {
    type Target = [T];
    #[inline(always)]
    fn deref(&self) -> &[T] { unsafe { std::slice::from_raw_parts(self.f_block.f_start.as_ptr(), self.f_count) } }
}
impl<T> std::ops::DerefMut for Vector<T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [T] {
        is_its_own(self);
        unsafe { std::slice::from_raw_parts_mut(self.f_block.f_start.as_ptr(), self.f_count) }
    }
}
/// The bytes of a literal belong to the program, so nobody may change or free them. Their block
/// has the size 0.
#[inline(always)]
fn is_its_own<T>(items: &Vector<T>) {
    if cfg!(debug_assertions) { debug_check(items.f_count <= items.f_block.f_size, "a list") }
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
/// For a crate that keeps a `&mut Vector<u8>` and writes into it.
impl std::io::Write for Vector<u8> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let mut own = rust_vec(std::mem::take(self));
        own.extend_from_slice(bytes);
        *self = vector_from(own);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

impl<T> FromIterator<T> for Vector<T> {
    fn from_iter<I: IntoIterator<Item = T>>(items: I) -> Self {
        let items = items.into_iter();
        let mut v = super::vector_with_capacity(items.size_hint().0);
        vector_extend(&mut v, items);
        v
    }
}
/// What a loop or a chain goes over, if it is known how many rounds it has.
///
/// # Safety
/// There are never more rounds than this.
pub unsafe trait Rounds { fn rounds(&self) -> usize; }
unsafe impl<T: Int> Rounds for std::ops::Range<T> where Self: Iterator { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<T: Int> Rounds for std::ops::RangeInclusive<T> where Self: Iterator { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<T> Rounds for std::slice::Iter<'_, T> { fn rounds(&self) -> usize { self.len() } }
unsafe impl<T> Rounds for std::slice::IterMut<'_, T> { fn rounds(&self) -> usize { self.len() } }
unsafe impl<T, const N: usize> Rounds for std::array::IntoIter<T, N> { fn rounds(&self) -> usize { self.len() } }
unsafe impl<T> Rounds for Items<T> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<'a, T: Copy + 'a, I: Iterator<Item = &'a T> + Rounds> Rounds for std::iter::Copied<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds, U, F: FnMut(I::Item) -> U> Rounds for Mapped<I, F> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds> Rounds for Enumerate<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: DoubleEndedIterator + Rounds> Rounds for std::iter::Rev<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds> Rounds for Take<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<I: Iterator + Rounds> Rounds for Skip<I> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<A: Iterator + Rounds, B: Iterator + Rounds> Rounds for Zip<A, B> { fn rounds(&self) -> usize { self.size_hint().0 } }
unsafe impl<A: Iterator + Rounds, B: Iterator<Item = A::Item> + Rounds> Rounds for Chain<A, B> { fn rounds(&self) -> usize { self.size_hint().0 } }
/// `xs.extend (ys.map f)`: without a Vector in between.
pub fn vector_extend<T>(v: &mut Vector<T>, items: impl IntoIterator<Item = T>) {
    let mut items = items.into_iter();
    let known = items.size_hint().0;
    super::vector_reserve(v, known);
    // There is room for the ones that were announced, so they need no check.
    let (start, mut count) = (v.f_block.f_start.as_ptr(), v.f_count);
    items.by_ref().take(known).for_each(|x| {
        unsafe { start.add(count).write(x) }
        count += 1;
    });
    v.f_count = count;
    items.for_each(|x| super::vector_push(v, x));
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

// ---- borrows of a String and a Vector

/// `&String`: where the text is and how long. So a part of a text is one too,
/// and Rust checks how long it lasts.
#[derive(Clone, Copy, Eq, PartialOrd, Ord)]
pub struct Str<'a>(pub &'a str);
/// `&Vector<T>`, the same for items.
#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct List<'a, T>(pub &'a [T]);
impl<T> Clone for List<'_, T> { #[inline(always)] fn clone(&self) -> Self { *self } }
impl<T> Copy for List<'_, T> {}
impl PartialEq for Str<'_> {
    #[inline(always)]
    fn eq(&self, o: &Self) -> bool { same_bytes(self.0.as_bytes(), o.0.as_bytes()) }
}
impl std::ops::Deref for Str<'_> { type Target = str; #[inline(always)] fn deref(&self) -> &str { self.0 } }
impl<'a, T> IntoIterator for List<'a, T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    #[inline(always)]
    fn into_iter(self) -> Self::IntoIter { self.0.iter() }
}
impl<T> std::ops::Deref for List<'_, T> { type Target = [T]; #[inline(always)] fn deref(&self) -> &[T] { self.0 } }
impl Hash for Str<'_> { #[inline(always)] fn hash<H: std::hash::Hasher>(&self, h: &mut H) { h.write(self.0.as_bytes()) } }
impl Show for Str<'_> {
    fn debug(&self, out: &mut String) { out.push_str(&format!("{:?}", self.0)) }
    fn display(&self, out: &mut String) { super::string_push_str(out, *self) }
}
impl<T: Show> Show for List<'_, T> {
    fn debug(&self, out: &mut String) { out.push('['); list(self.0.iter(), out); out.push(']') }
}
impl<'a> Str<'a> {
    #[inline(always)]
    pub fn bytes(self) -> List<'a, u8> { List(self.0.as_bytes()) }
    /// For generic code, which only knows a `&T`.
    #[inline(always)]
    pub fn whole(self) -> Lent<'a, String> { lend_text(self.0) }
    #[inline(always)]
    pub fn own(self) -> String { super::string_clone(self) }
}
impl<'a, T> List<'a, T> {
    #[inline(always)]
    pub fn whole(self) -> Lent<'a, Vector<T>> { lend_list(self.0) }
    #[inline(always)]
    pub fn own(self) -> Vector<T> where T: Clone { super::vector_clone(self) }
}
/// Rust's own borrow of a String or a Vector as one of these, which stay as they are.
pub trait Lend { type To; fn lend(self) -> Self::To; }
impl<'a> Lend for &'a String { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { Str(self) } }
impl<'a> Lend for &'a mut String { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { Str(self) } }
// What is inside a Rust value stays as it is.
impl<'a> Lend for &'a std::string::String { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a, T> Lend for &'a Vec<T> { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a, T> Lend for &'a [T] { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a, T, const N: usize> Lend for &'a [T; N] { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'a> Lend for &'a str { type To = Self; #[inline(always)] fn lend(self) -> Self { self } }
impl<'b, 'a> Lend for &'b Str<'a> { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { *self } }
impl<'a> Lend for Str<'a> { type To = Str<'a>; #[inline(always)] fn lend(self) -> Str<'a> { self } }
impl<'a, T> Lend for &'a Vector<T> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { List(self) } }
impl<'a, T> Lend for &'a mut Vector<T> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { List(self) } }
impl<'a, T> Lend for List<'a, T> { type To = List<'a, T>; #[inline(always)] fn lend(self) -> List<'a, T> { self } }
#[inline(always)]
pub fn lend<L: Lend>(x: L) -> L::To { x.lend() }

// ---- String: what Rust needs to know about `std/core/string.nz`

impl std::ops::Deref for String {
    type Target = str;
    #[inline(always)]
    fn deref(&self) -> &str { unsafe { std::str::from_utf8_unchecked(&self.f_utf8) } }
}
impl Default for String { fn default() -> Self { String::new() } }
impl PartialEq for String {
    #[inline]
    fn eq(&self, o: &Self) -> bool { same_bytes(self.as_bytes(), o.as_bytes()) }
}
impl Eq for String {}
/// `Folded` counts the length in, so nothing has to mark the end.
impl Hash for String { fn hash<H: std::hash::Hasher>(&self, h: &mut H) { h.write(self.as_bytes()) } }

/// A String that points at text it doesn't own. It has no room, so it
/// never writes to the text or frees it.
#[inline(always)]
pub const fn text(text: &str) -> String { with_room(text.as_ptr().cast_mut(), text.len(), 0) }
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

/// Makes the text longer by `size` bytes. `write` has to fill them, and gets a place with
/// `room` for more.
#[inline]
fn write_more(out: &mut String, size: usize, room: usize, write: impl FnOnce(&mut [std::mem::MaybeUninit<u8>])) {
    let start = out.len();

    if start + room > out.f_utf8.f_block.f_size {
        vector_grow(&mut out.f_utf8, room, "decimal");
    }

    // SAFETY: there is room for this many bytes after the text.
    write(unsafe {
        let place = out.f_utf8.f_block.f_start.as_ptr().add(start);
        std::slice::from_raw_parts_mut(place.cast(), room)
    });
    out.f_utf8.f_count = start + size;
}
#[inline]
fn decimal(out: &mut String, n: u64) {
    let size = digits_of(n);
    write_more(out, size, size, |place| write_digits(place, n))
}

/// So that the text of a value can be written as Rust's own is.
impl String {
    pub fn new() -> Self { text("") }
    #[inline]
    pub fn push_str(&mut self, more: &str) { super::string_push_str(self, Str(more)) }
    pub fn push(&mut self, c: char) { super::string_push(self, c) }
}
impl std::fmt::Write for String {
    fn write_str(&mut self, more: &str) -> std::fmt::Result { Ok(self.push_str(more)) }
}

// ---- values that go to Rust crates and come back

/// A String or a Vector around something that Rust owns, for a program that
/// only borrows it. It is behind a `&`, so nothing changes or frees it.
pub struct Lent<'a, T>(std::mem::ManuallyDrop<T>, std::marker::PhantomData<&'a T>);
impl<T> std::ops::Deref for Lent<'_, T> {
    type Target = T;
    #[inline(always)]
    fn deref(&self) -> &T { &self.0 }
}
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
    is_its_own(&*items);
    // SAFETY: the memory is from the same allocator, with this many slots.
    unsafe { Vec::from_raw_parts(items.f_block.f_start.as_ptr(), items.f_count, items.f_block.f_size) }
}
pub fn rust_debug<T: Show>(x: &T, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    let mut out = String::new();
    x.debug(&mut out);
    f.pad(&rust_text(out))
}

// ---- standard library stand-ins

pub fn clone<T: Clone>(x: &T) -> T { x.clone() }
pub fn drop<T>(_: T) {}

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
stops! { fn no_item(at: &str) { trap("this pool has no item with this id", at) } }
#[inline(always)]
pub fn at<'a, T>(v: &'a [T], i: usize, at: &str) -> &'a T { &v[index(i, v.len(), at)] }
pub fn vector_swap<T>(v: &mut Vector<T>, i: usize, j: usize, at: &str) {
    let (i, j) = (index(i, v.len(), at), index(j, v.len(), at));
    super::vector_swap(v, i, j)
}
#[inline(always)]
fn is_inside(r: &Range<usize>, len: usize, at: &str) {
    if r.start > r.end || r.end > len {
        trap(&format!("the range {}..{} is out of bounds for length {len}", r.start, r.end), at)
    }
}
pub fn vector_slice<T: Copy>(v: List<'_, T>, r: Range<usize>, at: &str) -> Vector<T> {
    is_inside(&r, v.len(), at);
    super::vector_slice(v, r.start, r.end)
}
pub fn vector_append<T: Copy>(v: &mut Vector<T>, from: List<'_, T>, start: usize, end: usize, at: &str) {
    let items = from.get(start..end).unwrap_or_else(|| trap("these items aren't in the Vector", at));
    super::vector_append(v, items.as_ptr().cast_mut(), items.len())
}
/// Gives a text room for this many more bytes. A call that gets a borrow of the text
/// would keep its length in memory, which makes a loop that adds to it slower.
#[inline(always)]
pub fn vector_grow(text: &mut Vector<u8>, more: usize, at: &str) {
    let block = &mut text.f_block;
    let (start, size) = grown(block.f_start.as_ptr(), block.f_size, text.f_count, more, at);
    block.f_start = start_of(start);
    block.f_size = size;
}
/// The size at least doubles, so adding a little at a time stays cheap. A size of 0 is
/// that of a literal, whose memory isn't its own.
#[cold]
#[inline(never)]
fn grown(start: *mut u8, size: usize, count: usize, more: usize, at: &str) -> (*mut u8, usize) {
    let new = Num::add(count, more, at).max(size.max(count) * 2).max(16);
    if size > 0 { return (resize(start, size, new), new) }
    let own = alloc(new);
    // SAFETY: the text has `count` bytes, and `own` has room for more.
    unsafe { std::ptr::copy_nonoverlapping(start, own, count) };
    (own, new)
}
/// Keeps the order of items with equal keys. `is_cheap` is about the key: if it is only read from the
/// item, small items can move at once. Else it is worked out once for each item, and the items move
/// when their places are known.
pub fn vector_sort_by<T, K: Ord>(v: &mut [T], mut key: impl FnMut(&T) -> K, is_cheap: bool) {
    if is_cheap && size_of::<T>() <= 24 { return v.sort_by_key(key) }

    // Rust asks for no key here, but the function may do more than give one.
    if v.len() < 2 { return v.iter().for_each(|item| drop(key(item))) }

    // Many equal keys take a stable sort half as long, but it loses for many texts.
    let Ok(count) = u32::try_from(v.len()) else { return v.sort_by_cached_key(key) };
    if std::mem::needs_drop::<K>() { return v.sort_by_cached_key(key) }

    let mut keys: Vec<(K, u32)> = v.iter().zip(0..count).map(|(item, i)| (key(item), i)).collect();
    keys.sort_by(|a, b| a.0.cmp(&b.0));

    for i in 0..keys.len() {
        // Whatever belongs here went to where the earlier swaps say.
        let mut from = keys[i].1;
        while (from as usize) < i { from = keys[from as usize].1 }
        keys[i].1 = from;
        v.swap(i, from as usize);
    }
}

pub trait HasSize: Int {
    /// At least as far from 0 as the number is, or one less for a negative one.
    fn size(self) -> Self;
    fn or(self, o: Self) -> Self;
}
macro_rules! has_size { ($($t:ident)*) => { $(
    impl HasSize for $t {
        #[inline(always)] fn size(self) -> $t { if $t::MIN == 0 { self } else { self ^ (self >> ($t::BITS - 1)) } }
        #[inline(always)] fn or(self, o: $t) -> $t { self | o }
    }
)* } }
has_size! { i8 i16 i32 i64 isize u8 u16 u32 u64 usize }
// The steps of a chain. They do nothing until something asks for an item. Their
// types have a name, so Rust knows that dropping one doesn't use what it borrows.
use std::iter::{Chain, Copied, Enumerate, Filter, FilterMap, FlatMap, Map as Mapped, Skip, StepBy, Take, Zip};
pub fn steps_map<I: Iterator, U, F: FnMut(I::Item) -> U>(it: I, f: F) -> Mapped<I, F> { it.map(f) }
pub fn items_collect<T>(it: impl Iterator<Item = T>) -> Vector<T> { it.collect() }

/// A function that looks at an item: it gets a borrow, or a copy if that is as cheap.
pub trait Look<T, R> {
    fn at(&mut self, x: &T) -> R;
}

pub fn result_expect<T, E>(x: Result<T, E>, m: Str<'_>, at: &str) -> T { x.unwrap_or_else(|_| trap(m.0, at)) }

// ---- raw memory: `unsafe` is checked in the Nozomi code

pub fn debug_check(ok: bool, at: &str) {
    if !ok { trap("an unsafe operation was used outside its rules", at) }
}

pub fn alloc<T>(count: usize) -> *mut T {
    let layout = std::alloc::Layout::array::<T>(count).unwrap_or_else(|_| trap("this is too much memory", "alloc"));
    if layout.size() == 0 { return std::ptr::dangling_mut() }
    let p = unsafe { std::alloc::alloc(layout) };
    if p.is_null() { trap("this is too much memory", "alloc") }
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
    if p.is_null() { trap("this is too much memory", "resize") }
    p.cast()
}
pub trait Pointer: Copy { type To; fn at(self) -> *const Self::To; fn add(self, n: usize) -> Self; }
impl<T> Pointer for *mut T { type To = T; fn at(self) -> *const T { self } fn add(self, n: usize) -> Self { unsafe { self.add(n) } } }
impl<T> Pointer for *const T { type To = T; fn at(self) -> *const T { self } fn add(self, n: usize) -> Self { unsafe { self.add(n) } } }
/// A Table keeps its places, which are smaller, in a block of words.
pub fn ptr_cast<T, U>(p: *mut T) -> *mut U { p.cast() }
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
pub fn ptr_place_mut<'a, T>(p: *mut T) -> &'a mut T { unsafe { &mut *p } }
impl<T> Show for *mut T { fn debug(&self, out: &mut String) { out.push_str("*mut") } }
impl<T> Show for *const T { fn debug(&self, out: &mut String) { out.push_str("*mut") } }

pub fn default<T: Default>() -> T { T::default() }
pub fn replace<T>(place: &mut T, new: T) -> T { std::mem::replace(place, new) }

// ---- atomics

/// The hash of a map's key: each word is folded into a 128-bit product, as
/// foldhash and wyhash do.
pub fn hash<K: Hash>(key: &K, seed: u64) -> u64 {
    let mut h = Folded(seed);
    key.hash(&mut h);
    h.0
}
/// The 8 bytes from `at` on, the first one in the lowest place.
#[inline(always)]
pub fn eight_bytes(bytes: List<'_, u8>, at: usize) -> u64 { u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) }
pub fn trailing_zeros(x: u64) -> u32 { x.trailing_zeros() }
/// Fewer than eight bytes as a number. For so few, a call of `memcpy` takes longer than the
/// rest of a hash.
#[inline(always)]
fn few_bytes(bytes: &[u8]) -> u64 {
    let n = bytes.len();
    let four = |bytes: &[u8; 4]| u32::from_le_bytes(*bytes) as u64;

    match (bytes.first_chunk(), bytes.last_chunk()) {
        (Some(first), Some(last)) => four(first) | four(last) << ((n - 4) * 8),
        _ if n == 0 => 0,
        // All three are there also if there are only one or two.
        _ => bytes[0] as u64 | (bytes[n / 2] as u64) << (n / 2 * 8) | (bytes[n - 1] as u64) << ((n - 1) * 8),
    }
}
/// Are the bytes the same? Up to 32 are compared without a call of `memcmp`.
#[inline(always)]
fn same_bytes(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();

    match n {
        _ if n != b.len() => false,
        0..8 => few_bytes(a) == few_bytes(b),
        8..=16 => {
            let differs = |at| eight_bytes(List(a), at) ^ eight_bytes(List(b), at);
            differs(0) | differs(n - 8) == 0
        }
        17..=32 => {
            let ends = |x: &[u8]| (x.first_chunk().map(sixteen_bytes), x.last_chunk().map(sixteen_bytes));
            ends(a) == ends(b)
        }
        _ => a == b,
    }
}
fn sixteen_bytes(bytes: &[u8; 16]) -> u128 { u128::from_le_bytes(*bytes) }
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
        let mixed = self.0.rotate_left(32) ^ 0x9E37_79B9_7F4A_7C15 ^ n as u64;
        let mut sixteen = |bytes: &[u8; 16]| {
            let both = sixteen_bytes(bytes);
            self.words(both as u64, (both >> 64) as u64 ^ mixed);
        };

        if let Some(last) = bytes.last_chunk() {
            for block in bytes[..n - 1].chunks_exact(16) { sixteen(block.try_into().unwrap()) }
            return sixteen(last);
        }

        match (bytes.first_chunk(), bytes.last_chunk()) {
            (Some(first), Some(last)) => self.words(u64::from_le_bytes(*first), u64::from_le_bytes(*last) ^ mixed),
            _ => self.words(few_bytes(bytes), mixed),
        }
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

// ---- Sorting many items that lead to other memory

// The interpreter and built programs share this file.

// ---- Boxes that are filled again

pub mod arguments {
// What the arguments of a program say. `nozomi run` uses this file, and a
// built program has it as a module, so both read them alike.

/// A `~name` of `main`.
pub struct Flag<'a> {
    pub name: &'a str,
    /// It takes no value.
    pub is_switch: bool,
}

/// What a program says about its arguments. See `usage.rs`.
pub struct Texts<'a> {
    /// The docs of `main`.
    pub about: &'a str,
    /// The parameters, which come after the name of the program.
    pub usage: &'a str,
    /// The docs of the parameters.
    pub help: &'a str,
}

impl Texts<'_> {
    pub fn usage(&self, program: &str) -> String {
        format!("usage: {program}{}", self.usage)
    }
}

/// Why the program doesn't run: it was asked for help, or the arguments don't fit.
pub struct Stop {
    pub text: String,
    pub is_help: bool,
}

impl From<String> for Stop {
    fn from(text: String) -> Stop {
        Stop { text, is_help: false }
    }
}

pub struct Given {
    pub positional: Vec<String>,
    /// The value of each flag, but none for a switch.
    pub flags: Vec<(String, Option<String>)>,
}

/// If the arguments don't fit, what to print. Without `HAS_FLAGS`, a program is smaller.
pub fn read<const HAS_FLAGS: bool>(
    program: &str,
    texts: &Texts,
    flags: &[Flag],
    arguments: Vec<String>,
) -> Result<Given, Stop> {
    if arguments.iter().take_while(|a| *a != "--").any(|a| a == "--help") {
        let about = if texts.about.is_empty() { "" } else { "\n\n" };
        let text = format!("{}{about}{}{}", texts.about, texts.usage(program), texts.help);
        return Err(Stop { text, is_help: true });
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
        let usage = texts.usage(program);

        if !HAS_FLAGS {
            return Err(format!("there is no flag `{argument}`\n{usage}").into());
        }

        let name = name.replace('-', "_");
        let Some(flag) = flags.iter().find(|flag| flag.name == name) else {
            return Err(format!("there is no flag `{argument}`{}\n{usage}", near(flags, &argument)).into());
        };
        let value = if flag.is_switch { None } else { left.next() };

        if value.is_none() && !flag.is_switch {
            return Err(format!("`{argument}` needs a value\n{usage}").into());
        }

        given.flags.push((name, value));
    }

    Ok(given)
}

/// The flag that was probably meant.
fn near(flags: &[Flag], argument: &str) -> String {
    let (written, value) = argument.split_once('=').unwrap_or((argument, ""));
    let flags = flags.iter().map(|flag| (distance(written, &dashed(flag.name)), flag));
    let near = flags.filter(|(distance, _)| *distance <= 2 && distance * 2 <= written.len() - 2);

    match near.min_by_key(|(distance, flag)| (*distance, flag.name)) {
        Some((_, flag)) if !flag.is_switch && !value.is_empty() => {
            format!(": did you mean `{} {value}`?", dashed(flag.name))
        }
        Some((_, flag)) => format!(": did you mean `{}`?", dashed(flag.name)),
        None => String::new(),
    }
}

pub fn dashed(name: &str) -> String {
    format!("--{}", name.replace('_', "-"))
}

/// How many letters to change, add, remove or swap with the next one to make `a` out of `b`.
pub fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows: Vec<Vec<usize>> = vec![(0..=b.len()).collect()];

    for i in 0..a.len() {
        let mut row = vec![i + 1];

        for j in 0..b.len() {
            let changed = rows[i][j] + usize::from(a[i] != b[j]);
            let mut least = changed.min(rows[i][j + 1] + 1).min(row[j] + 1);

            if i > 0 && j > 0 && a[i] == b[j - 1] && a[i - 1] == b[j] {
                least = least.min(rows[i - 1][j - 1] + 1);
            }

            row.push(least);
        }

        rows.push(row);
    }

    rows[a.len()][b.len()]
}
}
mod decimals {
// Writes numbers as text. For a decimal that is the shortest one that is the same number
// when it is read again, digit by digit what Rust writes. Raffaello Giulietti's Schubfach
// finds the digits. And it reads most of them back, the way of Daniel Lemire.

use std::mem::MaybeUninit;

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

/// 10^0 to 10^19.
static TENS: [u64; 20] = {
    let mut tens = [1; 20];
    let mut n = 1;

    while n < 20 {
        tens[n] = 10 * tens[n - 1];
        n += 1;
    }

    tens
};

/// How many digits a number has.
#[inline]
pub fn digits_of(n: u64) -> usize {
    // It has as many as the next odd one, and 0 has one too.
    let n = n | 1;
    // The logarithm: 1233 / 4096 is a bit less than log10(2).
    let about = ((64 - n.leading_zeros()) * 1233 >> 12) as usize;
    about + usize::from(n >= TENS[about])
}

/// Rust has `write_copy_of_slice` for this, but not yet in 1.85.
#[inline(always)]
fn copy(place: &mut [MaybeUninit<u8>], text: &[u8]) {
    for (place, byte) in place.iter_mut().zip(text) {
        place.write(*byte);
    }
}

/// Fills all of `place` with the digits of a number, two at a time.
#[inline]
pub fn write_digits(place: &mut [MaybeUninit<u8>], mut n: u64) {
    let mut pairs = place.rchunks_exact_mut(2);

    for pair in &mut pairs {
        copy(pair, &PAIRS[(n % 100) as usize]);
        n /= 100;
    }

    if let [first] = pairs.into_remainder() {
        first.write(b'0' + n as u8);
    }
}

/// The most digits that a decimal needs.
const DIGITS: usize = 17;
/// So many zeros can be before them.
const ZEROS: usize = 4;
const ROOM: usize = 40;

/// A decimal that isn't 0, as text.
pub struct Decimal {
    /// `ZEROS` zeros, `DIGITS` digits, and zeros again.
    text: [u8; ROOM],
    /// How many digits there are without the zeros at the end.
    shown: usize,
    /// How many digits are before the point. Below 0, so many zeros come after it.
    before: i32,
}

impl Decimal {
    /// The shortest one that is read as `whole * 2^power`. `is_near` says that the next
    /// smaller number is only half as far away as the next larger one.
    #[inline]
    pub fn new(whole: u64, power: i32, is_near: bool) -> Decimal {
        let quick = if is_near { None } else { quick(whole, power) };
        let (digits, before) = quick.unwrap_or_else(|| exact(whole, power, is_near));
        let (start, right) = (digits / TENS[8], eight_digits(digits % TENS[8]));
        let (first, left) = (start / TENS[8], eight_digits(start % TENS[8]));
        let zeros = (u128::from(right) << 64 | u128::from(left)).leading_zeros() / 8;

        let mut text = [b'0'; ROOM];
        text[ZEROS] += first as u8;
        text[ZEROS + 1..ZEROS + 9].copy_from_slice(&(left + AS_TEXT).to_le_bytes());
        text[ZEROS + 9..ZEROS + 17].copy_from_slice(&(right + AS_TEXT).to_le_bytes());
        Decimal { text, shown: DIGITS - zeros as usize, before }
    }

    /// How many bytes the text has, and how many `write` needs.
    #[inline]
    pub fn size(&self) -> (usize, usize) {
        let size = match usize::try_from(self.before) {
            Ok(before) if before >= self.shown && before > 0 => before,
            Ok(before) if before > 0 => self.shown + 1,
            _ => 2 + self.before.unsigned_abs() as usize + self.shown,
        };
        (size, size.max(ROOM))
    }

    /// Writes the text at the start of `place`. What comes after it doesn't matter, so
    /// for a usual number it is always the same few steps, however long it is.
    #[inline]
    pub fn write(&self, place: &mut [MaybeUninit<u8>]) {
        let digits = &self.text[ZEROS..];
        let point = self.before.max(1) as usize;

        if (1..=DIGITS as i32).contains(&self.before) {
            copy(&mut place[..24], &digits[..24]);

            if self.shown > point {
                place[point].write(b'.');
                copy(&mut place[point + 1..point + 17], &digits[point..point + 16]);
            }
        } else if self.before > 0 {
            let (start, zeros) = place.split_at_mut(DIGITS);
            copy(start, &digits[..DIGITS]);
            zeros.fill(MaybeUninit::new(b'0'));
        } else {
            let zeros = self.before.unsigned_abs() as usize;
            place[0].write(b'0');
            place[1].write(b'.');

            if zeros <= ZEROS {
                copy(&mut place[2..26], &self.text[ZEROS - zeros..][..24]);
            } else {
                place[2..2 + zeros].fill(MaybeUninit::new(b'0'));
                copy(&mut place[2 + zeros..][..self.shown], &digits[..self.shown]);
            }
        }
    }
}

/// What makes eight digits text.
const AS_TEXT: u64 = u64::from_ne_bytes([b'0'; 8]);

/// The digits of a number below 10^8, each in a byte of its own, and the first one in the
/// lowest. It takes all of them apart at the same time: into two numbers of four digits,
/// then four of two, then eight of one. A division is a multiplication and a shift.
#[inline]
fn eight_digits(n: u64) -> u64 {
    let fours = n / 10_000 | n % 10_000 << 32;
    let hundreds = (fours * 10_486 >> 20) & 0x7f_0000_007f;
    let twos = hundreds | (fours - 100 * hundreds) << 16;
    let tens = (twos * 103 >> 10) & 0x000f_000f_000f_000f;
    tens | (twos - 10 * tens) << 8
}

/// 10^-297, 10^-270 … 10^324: the first 192 bits of each, rounded up. All the powers
/// between them follow from these, exactly enough.
static POWERS: [[u64; 3]; 24] = [
    [0xa76c582338ed2621, 0xaf2af2b80af6f24e, 0x657c8f4d43323a37],
    [0x873e4f75e2224e68, 0x5a7744a6e804a291, 0xcc35eddfcf0996d8],
    [0xda7f5bf590966848, 0xaf39a475506a899e, 0xa30294cc2934e663],
    [0xb080392cc4349dec, 0xbd8d794d96aacfb3, 0xfe13a5c86af64419],
    [0x8e938662882af53e, 0x547eb47b7282ee9c, 0x41b0230e1421487e],
    [0xe65829b3046b0afa, 0x0cb4a5a3112a5112, 0xa3b561b1cb208397],
    [0xba121a4650e4ddeb, 0x92f34d62616ce413, 0x21a0183e10583cd4],
    [0x964e858c91ba2655, 0x3a6a07f8d510f86f, 0xe9082f25e9c5e9ed],
    [0xf2d56790ab41c2a2, 0xfae27299423fb9c3, 0x3695dad7e8858902],
    [0xc428d05aa4751e4c, 0xaa97e14c3c26b886, 0x96842dc95323f5a9],
    [0x9e74d1b791e07e48, 0x775ea264cf55347d, 0xca49f1c05120c9c8],
    [0x8000000000000000, 0x0000000000000000, 0x0000000000000000],
    [0xcecb8f27f4200f3a, 0x0000000000000000, 0x0000000000000000],
    [0xa70c3c40a64e6c51, 0x999090b65f67d924, 0x0000000000000000],
    [0x86f0ac99b4e8dafd, 0x69a028bb3ded71a3, 0xdf9f915627c04e28],
    [0xda01ee641a708de9, 0xe80e6f4820cc9495, 0xd74baad03bc1d8d4],
    [0xb01ae745b101e9e4, 0x5ec05dcff72e7f8f, 0xc04c79ffe3243020],
    [0x8e41ade9fbebc27d, 0x14588f13be847307, 0x23bd6a2059c002f6],
    [0xe5d3ef282a242e81, 0x8f1668c8a86da5fa, 0xf0b5ccf5176ecc7d],
    [0xb9a74a0637ce2ee1, 0x6d953e2bd7173692, 0x88efb0037ac08bdf],
    [0x95f83d0a1fb69cd9, 0x4abdaf101564f98e, 0x0d5a4af7b3a98e48],
    [0xf24a01a73cf2dccf, 0xbc633b39673c8cec, 0x3d9c44cd2f36917d],
    [0xc3b8358109e84f07, 0x0a862f80ec4700c8, 0x02606ea01029dc38],
    [0x9e19db92b4e31ba9, 0x6c07a2c26a8346d1, 0x4944d9f52cd0dec3],
];
const FIRST_POWER: i32 = -297;

/// 5^0 to 5^26, each moved to the left until its first bit is set.
static FIVES: [u64; 27] = {
    let mut fives = [0; 27];
    let mut n = 0;

    while n < 27 {
        let five = 5u64.pow(n as u32);
        fives[n] = five << five.leading_zeros();
        n += 1;
    }

    fives
};

/// The first 128 bits of 10^k, rounded up.
#[inline]
fn power_of_10(k: i32) -> (u64, u64) {
    // Most numbers need one of these, which has only zeros after its first 64 bits.
    if let Some(five) = usize::try_from(k).ok().and_then(|k| FIVES.get(k)) {
        return (*five, 0);
    }

    let place = (k - FIRST_POWER) as u32;
    let [a, b, c] = POWERS[(place / 27) as usize];
    let factor = u128::from(FIVES[(place % 27) as usize]);
    let low = u128::from(c) * factor;
    let middle = u128::from(b) * factor + (low >> 64);
    let high = u128::from(a) * factor + (middle >> 64);
    let (mut top, mut rest) = (high, middle as u64);

    // Both factors have their first bit set, so at most one is missing.
    if top >> 127 == 0 {
        top = top << 1 | u128::from(rest >> 63);
        rest <<= 1;
    }

    let top = top + u128::from(rest != 0 || low as u64 != 0);
    ((top >> 64) as u64, top as u64)
}

/// What `exact` finds, for a number of 53 bits that isn't near to the next smaller one. Both
/// ends of what is read as it are equally far away then, so one product is enough, not three.
/// `None` if the last bits, which can be wrong, would matter. They seldom do.
#[inline]
fn quick(whole: u64, power: i32) -> Option<(u64, i32)> {
    if whole < 1 << 52 {
        return None;
    }

    let k = (power * 1_262_611) >> 22;
    let shift = power + ((-k * 1_741_647) >> 19) + 1;
    let (high, low) = power_of_10(-k);
    let x = u128::from(whole << shift);
    let product = u128::from(high) * x + (u128::from(low) * x >> 64);
    let (digits, after) = ((product >> 64) as u64, product as u64);

    // How far it is from the last number that ends with a 0, and from both ends, in steps of
    // 2^-60. No sum of them is wrong by more than three steps.
    const ONE: u64 = 1 << 60;
    let last = digits % 10;
    let rest = last * ONE + (after >> 4);
    let to_end = high >> (5 - shift);
    let is_close = |a: u64, b: u64| a.wrapping_sub(b).wrapping_add(4) <= 8;

    if is_close(rest, to_end) || is_close(rest + to_end, 10 * ONE) || is_close(after >> 4, ONE / 2) {
        return None;
    }

    // One digit less is enough if a number that ends with a 0 is between the ends.
    let digits = if rest < to_end {
        digits - last
    } else if rest + to_end > 10 * ONE {
        digits - last + 10
    } else {
        digits + (after >> 63)
    };
    // It has 16 digits or 17.
    Some(if digits < TENS[16] { (10 * digits, k + 16) } else { (digits, k + 17) })
}

/// The shortest digits for `whole * 2^power`, with zeros behind them up to `DIGITS`, and how
/// many of them are before the point.
#[cold]
#[inline(never)]
fn exact(whole: u64, power: i32, is_near: bool) -> (u64, i32) {
    let (digits, power) = shortest(whole, power, is_near);
    let size = digits_of(digits);
    (digits * TENS[DIGITS - size], size as i32 + power)
}

/// The shortest digits, and the power of 10 of the last one, for `whole * 2^power`.
/// `is_near` says that the next smaller number is only half as far away as the next
/// larger one.
#[inline]
fn shortest(whole: u64, power: i32, is_near: bool) -> (u64, i32) {
    // floor(log10(2^power)), or of three quarters of that.
    let k = (power * 1_262_611 - if is_near { 524_031 } else { 0 }) >> 22;
    let shift = power + ((-k * 1_741_647) >> 19) + 1;
    let (high, low) = power_of_10(-k);

    // Four times the number, and both ends of what is read as it, divided by 10^k. The
    // last bit says whether something was cut off.
    let scaled = |x: u64| {
        let x = u128::from(x << shift);
        let y = u128::from(high) * x + ((u128::from(low) * x) >> 64);
        (y >> 64) as u64 | u64::from(y as u64 > 1)
    };
    let is_odd = whole & 1;
    let number = scaled(4 * whole);
    let from = scaled(4 * whole - 2 + u64::from(is_near)) + is_odd;
    let to = scaled(4 * whole + 2) - is_odd;
    let digits = number / 4;

    // Is there one with a digit less?
    if digits >= 10 {
        let fewer = digits / 10;
        let (is_below, is_above) = (from <= 40 * fewer, 40 * fewer + 40 <= to);

        if is_below != is_above {
            return (fewer + u64::from(is_above), k + 1);
        }
    }

    let (is_below, is_above) = (from <= 4 * digits, 4 * digits + 4 <= to);
    let is_up = if is_below != is_above { is_above } else { number >= 4 * digits + 2 };
    (digits + u64::from(is_up), k)
}
}
// ---- What a crate for Rust code has instead of `program.rs`: an error is a
// panic, and all else is up to the program that uses it.

// ---- What only a crate for Rust code has: an error is a panic, which Rust can catch.

fn stop(message: &str, at: &str, more: &str) -> ! {
    let place = if at.is_empty() { std::string::String::new() } else { format!("\n --> {at}") };
    panic!("{message}{place}{more}")
}

// ---- the SIMD types that `std/core/string.nz` searches with

// A program without SIMD types of its own gets this instead of `lanes.rs`: less for `rustc` to
// compile, with only `u8x8`, `u8x16` and `u8x64`, in one or four registers of sixteen bytes.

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
