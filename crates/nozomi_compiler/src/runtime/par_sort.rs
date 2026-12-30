
// ---- Sorting on all cores

/// A thread gets so many items at least. With fewer, waking it takes as long as what it does, and
/// a list for only two threads gains too little.
const FEWEST_TO_SORT: usize = if cfg!(miri) { 40 } else { 16_384 };
/// So many parts for each thread at the end, since some cores are slower than others.
const PARTS_OF_THREAD: usize = 4;
/// For each part, to find where it starts.
const SAMPLES_OF_PART: usize = 16;

fn sort_threads(count: usize) -> usize {
    if count < 3 * FEWEST_TO_SORT || WORKING.get() { 1 } else { cores().min(count / FEWEST_TO_SORT) }
}

/// A Vector, or a part of one.
pub trait ToSort<T> {
    fn items(&mut self) -> &mut [T];
    /// `sorted` has the same items in another order, so there are two of each until this ends.
    fn take(&mut self, sorted: Vector<T>);
}
impl<T> ToSort<T> for Vector<T> {
    fn items(&mut self) -> &mut [T] { self }
    fn take(&mut self, sorted: Vector<T>) {
        self.f_count = 0;
        *self = sorted;
    }
}
impl<T> ToSort<T> for [T] {
    fn items(&mut self) -> &mut [T] { self }
    fn take(&mut self, mut sorted: Vector<T>) {
        // SAFETY: they are equally long, and in different lists. Nothing is dropped here.
        unsafe { std::ptr::copy_nonoverlapping(sorted.as_ptr(), self.as_mut_ptr(), self.len()) }
        sorted.f_count = 0;
    }
}

/// Makes a Vector of all that leads to one.
pub fn whole<T>(v: &mut Vector<T>) -> &mut Vector<T> { v }

pub fn vector_par_sort_numbers<T: Ord + Copy + Send + Sync, V: ToSort<T> + ?Sized>(v: &mut V) {
    if sort_threads(v.items().len()) < 2 { return vector_sort_numbers(v.items()) }
    sort_in_parts(v, |run| run.sort_unstable(), T::cmp)
}
/// `has_borrows` is about the items.
pub fn vector_par_sort<T: Ord + Send + Sync, V: ToSort<T> + ?Sized>(v: &mut V, has_borrows: bool) {
    if sort_threads(v.items().len()) < 2 { return vector_sort(v.items(), has_borrows) }
    sort_in_parts(v, |run| run.sort(), T::cmp)
}
pub fn vector_par_sort_with<T: Send + Sync, V: ToSort<T> + ?Sized>(v: &mut V, order: impl Fn(&T, &T) -> i32 + Sync, has_borrows: bool) {
    if sort_threads(v.items().len()) < 2 { return vector_sort_with(v.items(), order, has_borrows) }
    let order = |a: &T, b: &T| order(a, b).cmp(&0);
    sort_in_parts(v, |run| run.sort_by(order), order)
}
/// See `vector_sort_by`.
pub fn vector_par_sort_by<T: Send + Sync, K: Ord + Send + Sync, V: ToSort<T> + ?Sized>(v: &mut V, key: impl Fn(&T) -> K + Sync, is_cheap: bool) {
    let items = v.items();
    let threads = sort_threads(items.len());
    if threads < 2 || u32::try_from(items.len()).is_err() { return vector_sort_by(items, key, is_cheap) }

    if is_cheap && size_of::<T>() <= 24 {
        return sort_in_parts(v, |run| run.sort_by_key(&key), |a, b| key(a).cmp(&key(b)));
    }

    let part = items.len().div_ceil(threads * PARTS_OF_THREAD);
    let mut keys = made_in_parts(items.len(), part, |i| (key(&items[i]), i as u32));
    sort_in_parts(&mut keys, |run| run.sort_by(|a, b| a.0.cmp(&b.0)), |a, b| a.0.cmp(&b.0));
    // SAFETY: each place is in `keys` once, and `take` ends that there are two of each item.
    let sorted = made_in_parts(items.len(), part, |i| unsafe { std::ptr::read(&items[keys[i].1 as usize]) });
    v.take(sorted);
}

/// See `keyed`. The items move on one core.
pub fn par_keyed<'a, T: Sync, K: Send>(items: &'a [T], key: impl Fn(&'a T) -> K + Sync) -> Vector<(K, usize)> {
    let part = items.len().div_ceil(sort_threads(items.len()) * PARTS_OF_THREAD).max(1);
    made_in_parts(items.len(), part, |i| (key(&items[i]), i))
}
pub fn par_keyed_lent<'a, T: Sync, K: Send>(items: &'a [T], key: impl Fn(<&'a T as Lend>::To) -> K + Sync) -> Vector<(K, usize)> where &'a T: Lend {
    par_keyed(items, |item| key(lend(item)))
}
pub fn par_places_in_order<K: Ord + Send + Sync>(mut keys: Vector<(K, usize)>) -> Vec<usize> {
    if sort_threads(keys.len()) < 2 {
        keys.sort_by(|a, b| a.0.cmp(&b.0));
    } else {
        sort_in_parts(&mut keys, |run| run.sort_by(|a, b| a.0.cmp(&b.0)), |a, b| a.0.cmp(&b.0));
    }

    keys.into_iter().map(|key| key.1).collect()
}

/// What `make` gives for each number below `count`.
fn made_in_parts<T: Send>(count: usize, part: usize, make: impl Fn(usize) -> T + Sync) -> Vector<T> {
    let mut made: Vector<T> = super::vector_with_capacity(count);
    // SAFETY: the slots belong to `made`, and nothing is in them yet.
    let slots = unsafe { std::slice::from_raw_parts_mut(made.f_block.f_start.as_ptr().cast::<std::mem::MaybeUninit<T>>(), count) };
    let mut parts: Vec<_> = slots.chunks_mut(part).zip((0..).step_by(part)).collect();
    par_for(&mut parts[..], |(slots, start)| {
        for (i, slot) in slots.iter_mut().enumerate() { slot.write(make(*start + i)); }
    });
    made.f_count = count;
    made
}

/// Sorts one run of the items for each thread, and then puts each part of the order together from
/// all runs. Equal items keep their order: one in an earlier run counts as smaller.
///
/// `sort` keeps their order too, unless nobody can tell them apart.
fn sort_in_parts<T: Send + Sync, V: ToSort<T> + ?Sized>(v: &mut V, sort: impl Fn(&mut [T]) + Sync, order: impl Fn(&T, &T) -> Ordering + Sync) {
    // Both end at the first item that isn't in its place.
    let items = v.items();
    if items.is_sorted_by(|a, b| order(a, b).is_le()) { return }
    if items.is_sorted_by(|a, b| order(a, b).is_gt()) { return items.reverse() }

    let count = items.len();
    let threads = sort_threads(count);
    let (parts, size) = (threads * PARTS_OF_THREAD, count.div_ceil(threads));
    let mut runs: Vec<&mut [T]> = items.chunks_mut(size).collect();
    par_for(&mut runs[..], |run| sort(run));
    let runs: Vec<&[T]> = items.chunks(size).collect();

    // The place of an item is its run, and where it is in there.
    let step = (count / (parts * SAMPLES_OF_PART)).max(1);
    let mut samples: Vec<(usize, usize)> = (0..count).step_by(step).map(|i| (i / size, i % size)).collect();
    samples.sort_by(|a, b| order(&runs[a.0][a.1], &runs[b.0][b.1]).then(a.cmp(b)));

    let mut sorted: Vector<T> = super::vector_with_capacity(count);
    // SAFETY: the slots belong to `sorted`, and nothing is in them yet.
    let mut slots = unsafe { std::slice::from_raw_parts_mut(sorted.f_block.f_start.as_ptr().cast::<std::mem::MaybeUninit<T>>(), count) };
    let mut starts = vec![0; runs.len()];
    let mut work = Vec::with_capacity(parts);

    for part in 1..=parts {
        let ends: Vec<usize> = match samples.get(part * samples.len() / parts) {
            Some(&(of, at)) => runs.iter().enumerate().map(|(i, run)| match i.cmp(&of) {
                Ordering::Less => run.partition_point(|x| order(x, &runs[of][at]).is_le()),
                Ordering::Equal => at,
                Ordering::Greater => run.partition_point(|x| order(x, &runs[of][at]).is_lt()),
            }).collect(),
            None => runs.iter().map(|run| run.len()).collect(),
        };
        // An `order` that contradicts itself could give an end before the start.
        let ends: Vec<usize> = ends.iter().zip(&starts).map(|(end, start)| *end.max(start)).collect();
        let pieces: Vec<&[T]> = runs.iter().zip(starts.iter().zip(&ends)).map(|(run, (start, end))| &run[*start..*end]).collect();
        let (own, rest) = slots.split_at_mut(pieces.iter().map(|piece| piece.len()).sum());
        (slots, starts) = (rest, ends);
        work.push((own, pieces));
    }

    par_for(&mut work[..], |(own, pieces)| {
        let start = own.as_mut_ptr().cast::<T>();
        let mut filled = 0;
        for piece in pieces {
            // SAFETY: `own` has room for all pieces. `take` comes below, so there are two
            // of each until then, and none is dropped if `order` stops the program.
            unsafe { std::ptr::copy_nonoverlapping(piece.as_ptr(), start.add(filled), piece.len()) }
            filled += piece.len();
        }
        // SAFETY: it was filled just now. The sort finds the pieces that are in order, and joins them.
        unsafe { std::slice::from_raw_parts_mut(start, filled) }.sort_by(&order);
    });

    sorted.f_count = count;
    v.take(sorted);
}
