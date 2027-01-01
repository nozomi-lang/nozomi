//! What a trait says about a type, and the same about a borrow of it, as in `petgraph`.

pub trait Places {
    type Place;
    fn start(&self) -> Self::Place;
    fn after(&self, place: &Self::Place) -> Option<Self::Place>;
}
impl<P: Places> Places for &P {
    type Place = P::Place;
    fn start(&self) -> P::Place {
        P::start(self)
    }
    fn after(&self, place: &P::Place) -> Option<P::Place> {
        P::after(self, place)
    }
}

pub struct Path {
    names: Vec<String>,
}
impl Path {
    pub fn new(names: Vec<String>) -> Path {
        Path { names }
    }
}
impl Places for Path {
    type Place = (usize, String);
    fn start(&self) -> (usize, String) {
        (0, self.names[0].clone())
    }
    fn after(&self, place: &(usize, String)) -> Option<(usize, String)> {
        let next = place.0 + 1;
        self.names.get(next).map(|name| (next, name.clone()))
    }
}

pub struct Walk<P: Places> {
    places: P,
    next: Option<P::Place>,
}
pub fn walk<P: Places>(places: P) -> Walk<P> {
    Walk { next: Some(places.start()), places }
}
impl<P: Places> Iterator for Walk<P> {
    type Item = P::Place;
    fn next(&mut self) -> Option<P::Place> {
        let place = self.next.take()?;
        self.next = self.places.after(&place);
        Some(place)
    }
}

/// Only a borrow of a `Path` is one, so there is no `Ends<Path>`, as with a spanning tree
/// of `petgraph`.
pub trait IntoEnds: Sized {
    fn ends(self) -> (String, String);
}
impl IntoEnds for &Path {
    fn ends(self) -> (String, String) {
        (self.names[0].clone(), self.names[self.names.len() - 1].clone())
    }
}
#[derive(Debug)]
pub struct Ends<P: IntoEnds>(Option<P>);
pub fn ends<P: IntoEnds>(path: P) -> Ends<P> {
    Ends(Some(path))
}
impl<P: IntoEnds> Iterator for Ends<P> {
    type Item = (String, String);
    fn next(&mut self) -> Option<(String, String)> {
        self.0.take().map(P::ends)
    }
}

/// Where a walk ends.
pub fn last_place<P: Places>(places: P) -> P::Place {
    let mut place = places.start();

    while let Some(next) = places.after(&place) {
        place = next;
    }

    place
}

/// As the `HeaderMap` of `http`: a name can have several values, and the loop that takes them
/// gives the name only with the first.
#[derive(Clone, Default)]
pub struct Labels {
    all: Vec<(String, Vec<u32>)>,
}

impl Labels {
    pub fn add(&mut self, name: &str, value: u32) {
        match self.all.iter_mut().find(|l| l.0 == name) {
            Some(label) => label.1.push(value),
            None => self.all.push((name.to_string(), vec![value])),
        }
    }
}

pub struct Sheet {
    labels: Labels,
}

impl Sheet {
    pub fn new(labels: Labels) -> Sheet {
        Sheet { labels }
    }

    pub fn labels(&self) -> &Labels {
        &self.labels
    }
}

impl IntoIterator for Labels {
    type Item = (Option<String>, u32);
    type IntoIter = std::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        let mut out = Vec::new();

        for (name, values) in self.all {
            let mut name = Some(name);
            out.extend(values.into_iter().map(|v| (name.take(), v)));
        }

        out.into_iter()
    }
}

impl<'a> IntoIterator for &'a Labels {
    type Item = (&'a String, &'a u32);
    type IntoIter = std::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        let all = self.all.iter().flat_map(|(name, values)| values.iter().map(move |v| (name, v)));
        all.collect::<Vec<_>>().into_iter()
    }
}
