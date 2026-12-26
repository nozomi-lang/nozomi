use crate::{Race, Random};

pub fn races() -> Vec<Race> {
    vec![
        // SAFETY: the pointer and the length are of the same Vec.
        ("sort_numbers", "vqsort", || {
            sort_numbers(|numbers| unsafe { vqsort_numbers(numbers.as_mut_ptr(), numbers.len()) })
        }),
    ]
}

unsafe extern "C" {
    fn vqsort_numbers(items: *mut u64, len: usize);
}

fn sort_numbers(sort: impl Fn(&mut Vec<u64>)) {
    let mut random = Random(42);
    let mut sum = 0u64;
    for _ in 0..10 {
        let mut numbers = Vec::new();
        for _ in 0..1_000_000 {
            numbers.push(random.next());
        }
        sort(&mut numbers);
        sum = sum.wrapping_add(numbers[500_000]);
    }
    println!("{sum}");
}
