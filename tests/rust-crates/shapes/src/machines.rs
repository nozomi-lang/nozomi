//! A type with several usual types, of which a method changes one.

use std::fmt::Debug;

#[derive(Debug, Default)]
pub struct Small;

#[derive(Debug, Default)]
pub struct Cold;

#[derive(Debug, Default)]
pub struct Quiet;

#[derive(Debug)]
pub struct Loud(pub u32);

#[derive(Debug)]
pub struct Machine<Size = Small, Heat = Cold, Sound = Quiet> {
    size: Size,
    heat: Heat,
    sound: Sound,
}

pub fn machine() -> Machine {
    Machine { size: Small, heat: Cold, sound: Quiet }
}

impl<Size, Heat, Sound> Machine<Size, Heat, Sound> {
    pub fn loud(self, by: u32) -> Machine<Size, Heat, Loud> {
        Machine { size: self.size, heat: self.heat, sound: Loud(by) }
    }

    pub fn without_sound(self) -> Machine<Size, Heat, ()> {
        Machine { size: self.size, heat: self.heat, sound: () }
    }
}

impl<Size: Debug, Heat: Debug, Sound: Debug> Machine<Size, Heat, Sound> {
    pub fn about(&self) -> String {
        format!("{:?} {:?} {:?}", self.size, self.heat, self.sound)
    }
}
