//! Values of which only a trait is known, behind an `Arc` or an `Rc`, as in `rustfft`.

use std::rc::Rc;
use std::sync::Arc;

pub trait Mill<T> {
    fn run(&self, all: &mut [T]);
    fn size(&self) -> usize;
    fn name(&self) -> String {
        format!("mill {}", self.size())
    }
}

struct Doubles(usize);

impl Mill<f32> for Doubles {
    fn run(&self, all: &mut [f32]) {
        all.iter_mut().for_each(|x| *x *= 2.0);
    }
    fn size(&self) -> usize {
        self.0
    }
}

#[derive(Default)]
pub struct Planner {
    made: Vec<Arc<dyn Mill<f32>>>,
}

impl Planner {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn plan(&mut self, size: usize) -> Arc<dyn Mill<f32>> {
        let mill: Arc<dyn Mill<f32>> = Arc::new(Doubles(size));
        self.made.push(mill.clone());
        mill
    }
    pub fn all(&self) -> Vec<Arc<dyn Mill<f32>>> {
        self.made.clone()
    }
    pub fn first(&self) -> Option<&Arc<dyn Mill<f32>>> {
        self.made.first()
    }
}

pub fn alone() -> Rc<dyn Mill<f32>> {
    Rc::new(Doubles(1))
}

pub fn size_of(mill: Arc<dyn Mill<f32>>) -> usize {
    mill.size()
}
