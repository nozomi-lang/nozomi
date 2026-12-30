
// ---- Boxes that are filled again

/// Takes the value out of a box, and gives the empty box too: `Box::write` puts another value of
/// the same type into it. If that never happens, its end only gives the memory back.
#[inline(always)]
pub fn emptied<T>(full: Box<T>) -> (T, Box<std::mem::MaybeUninit<T>>) {
    let at = Box::into_raw(full);
    // SAFETY: it comes from a box, and nobody else has it. The value is read once, and the new
    // box doesn't know of it, so it can't be dropped twice.
    unsafe { (at.read(), Box::from_raw(at.cast())) }
}
