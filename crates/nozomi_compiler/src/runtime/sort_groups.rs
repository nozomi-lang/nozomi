
// ---- Sorting many items that lead to other memory

/// Comparing two texts reads memory that is far from the texts' own places in
/// the Vector. With more of them than fit in the cache, a sort mostly waits for
/// that. So this first moves the items to groups that do fit, one for each part
/// of the order, and then sorts each group. It keeps the order of equal items.
///
/// `sort` is the ordinary one, which each group gets too. A sort of Rust's library is a lot of work
/// for `rustc`, and with another closure it is another sort. So nothing here has one of its own.
///
/// Returns false, with nothing moved, if an ordinary sort is as fast.
pub fn sort_in_groups<T, O: FnMut(&T, &T) -> Ordering>(
    items: &mut [T], order: &mut O, sort: impl Fn(&mut [T], &mut O), has_borrows: bool,
) -> bool {
    // Miri would take hours for the real sizes.
    const FEWEST: usize = if cfg!(miri) { 64 } else { 350_000 };
    const GROUP: usize = if cfg!(miri) { 8 } else { 16_384 };
    /// For each group, to find where it starts.
    const SAMPLES: usize = 8;

    let has_memory = has_borrows || std::mem::needs_drop::<T>();
    if !has_memory || items.len() < FEWEST {
        return false;
    }

    let groups = 1 << (items.len() / GROUP).min(256).ilog2();
    let samples = groups * SAMPLES;
    let step = items.len() / samples;

    // Rust's sort is good at items that are mostly in order, or in reverse.
    let falls = items.windows(2).step_by(step).take(samples).filter(|w| order(&w[1], &w[0]).is_lt()).count();
    if falls < samples / 8 || falls > samples - samples / 8 {
        return false;
    }

    // There are at most 2,048, for millions of items.
    let mut borders: Vec<&T> = Vec::with_capacity(samples);
    for item in items.iter().step_by(step).take(samples) {
        let place = borders.partition_point(|border| order(border, item).is_le());
        borders.insert(place, item);
    }
    let borders: Vec<&T> = borders.into_iter().skip(SAMPLES - 1).step_by(SAMPLES).collect();

    let mut sizes = vec![0; groups];
    let mut group_of = Vec::with_capacity(items.len());
    for item in &*items {
        let (mut group, mut half) = (0, groups / 2);
        while half > 0 {
            group += half * usize::from(order(borders[group + half - 1], item).is_lt());
            half /= 2;
        }
        sizes[group] += 1;
        group_of.push(group as u8);
    }
    move_to_groups(items, &mut group_of, &sizes);

    let mut rest = items;
    for size in sizes {
        let (group, others) = rest.split_at_mut(size);
        sort(group, order);
        rest = others;
    }
    true
}

/// First the groups of the upper half go behind those of the lower half, and
/// then each half is put in order. So there only has to be room for one half.
fn move_to_groups<T>(items: &mut [T], group_of: &mut [u8], sizes: &[usize]) {
    let half = sizes.len() / 2;
    let lower: usize = sizes[..half].iter().sum();
    let upper = items.len() - lower;
    let mut room: Vec<T> = Vec::with_capacity(lower.max(upper));
    let (start, room) = (items.as_mut_ptr(), room.as_mut_ptr());

    // SAFETY: `sizes` says how many items go to each place, so none goes past the
    // end of `items` or `room`. Nothing here can stop halfway, and at the end
    // each item is in `items` once.
    unsafe {
        scatter(start, group_of, &mut [start, room], |group| usize::from(group >= half));
        std::ptr::copy_nonoverlapping(room, start.add(lower), upper);
        put_lower_first(group_of, half, upper);

        let (lower_groups, upper_groups) = group_of.split_at(lower);
        let halves = [(start, lower_groups, &sizes[..half]), (start.add(lower), upper_groups, &sizes[half..])];

        for (start, group_of, sizes) in halves {
            let mut next = room;
            let mut places = Vec::with_capacity(half);
            for size in sizes {
                places.push(next);
                next = next.add(*size);
            }
            scatter(start, group_of, &mut places, |group| group & (half - 1));
            std::ptr::copy_nonoverlapping(room, start, group_of.len());
        }
    }
}

/// Puts the groups below `half` before the others, of which there are `upper`. Otherwise they keep
/// their order.
fn put_lower_first(group_of: &mut [u8], half: usize, upper: usize) {
    // It writes each one to both places and keeps one of them, as no processor can guess which.
    let mut others = vec![0; upper + 1];
    let (mut lower, mut higher) = (0, 0);
    for i in 0..group_of.len() {
        let group = group_of[i];
        let is_lower = usize::from(group) < half;
        group_of[lower] = group;
        others[higher] = group;
        lower += usize::from(is_lower);
        higher += usize::from(!is_lower);
    }
    group_of[lower..].copy_from_slice(&others[..upper]);
}

/// Copies each item to the next free place for its group.
unsafe fn scatter<T>(items: *const T, group_of: &[u8], places: &mut [*mut T], place_of: impl Fn(usize) -> usize) {
    for (i, group) in group_of.iter().enumerate() {
        let place = &mut places[place_of(usize::from(*group))];
        unsafe {
            std::ptr::copy(items.add(i), *place, 1);
            *place = place.add(1);
        }
    }
}
