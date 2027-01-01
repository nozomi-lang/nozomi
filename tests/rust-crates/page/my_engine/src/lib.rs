//! The crate that the examples in `docs/rust-crates.md` use.

pub trait System {
    fn step(&mut self, dt: f32);
    fn name(&self) -> &str;
    fn is_done(&self) -> bool {
        false
    }
}

#[derive(Default)]
pub struct World {
    systems: Vec<Box<dyn System>>,
}

impl World {
    pub fn new() -> World {
        World::default()
    }

    pub fn add(&mut self, system: impl System + 'static) {
        self.systems.push(Box::new(system));
    }

    pub fn tick(&mut self, dt: f32) {
        self.systems.retain(|system| !system.is_done());
        self.systems.iter_mut().for_each(|system| system.step(dt));
    }
}

pub fn first_of(count: usize, numbers: impl Iterator<Item = u32>) -> Vec<u32> {
    numbers.take(count).collect()
}

pub fn numbers_from(first: u32) -> impl Iterator<Item = u32> {
    first..
}

#[derive(Default)]
pub struct Game {
    on_frame: Vec<Box<dyn FnMut(u64) -> bool>>,
}

impl Game {
    pub fn new() -> Game {
        Game::default()
    }

    pub fn on_frame(&mut self, f: impl FnMut(u64) -> bool + 'static) {
        self.on_frame.push(Box::new(f));
    }

    pub fn run(&mut self) {
        for frame in 0.. {
            if !self.on_frame.iter_mut().all(|f| f(frame)) {
                break;
            }
        }
    }
}
