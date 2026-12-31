//! Functions that give an `impl Trait` that can't be in a box.

/// Its `Part` isn't in the brackets of `impl Collector<Fruit = X>`.
pub trait Collector {
    type Fruit;
    type Part;

    fn part(&self, n: u32) -> Self::Part;
    fn merge(&self, parts: Vec<Self::Part>) -> Self::Fruit;
    fn limit(&self) -> usize;
}

pub struct Top(usize);

struct Largest(usize);

impl Collector for Largest {
    type Fruit = Vec<(u32, String)>;
    type Part = u32;

    fn part(&self, n: u32) -> u32 {
        n
    }
    fn merge(&self, mut parts: Vec<u32>) -> Vec<(u32, String)> {
        parts.sort_by(|a, b| b.cmp(a));
        parts.truncate(self.0);
        parts.into_iter().map(|n| (n, format!("no. {n}"))).collect()
    }
    fn limit(&self) -> usize {
        self.0
    }
}

/// One with a name.
pub struct Count;

impl Collector for Count {
    type Fruit = usize;
    type Part = ();

    fn part(&self, _: u32) {}
    fn merge(&self, parts: Vec<()>) -> usize {
        parts.len()
    }
    fn limit(&self) -> usize {
        usize::MAX
    }
}

impl Top {
    pub fn with_limit(limit: usize) -> Top {
        Top(limit)
    }
    pub fn by_size(self) -> impl Collector<Fruit = Vec<(u32, String)>> {
        Largest(self.0)
    }
}

pub fn search<C: Collector>(numbers: &[u32], collector: &C) -> Result<C::Fruit, String> {
    if numbers.is_empty() {
        return Err("nothing to search".into());
    }

    Ok(collector.merge(numbers.iter().map(|n| collector.part(*n)).collect()))
}

/// A trait that no `dyn` can have, because of what `twice` gives.
pub trait Doubled {
    fn twice(&self) -> Self;
    fn size(&self) -> u32;
    fn done(self) -> String;
}

struct Steps(u32);

impl Doubled for Steps {
    fn twice(&self) -> Steps {
        Steps(self.0 * 2)
    }
    fn size(&self) -> u32 {
        self.0
    }
    fn done(self) -> String {
        format!("done after {}", self.0)
    }
}

pub fn steps(n: u32) -> impl Doubled {
    Steps(n)
}
