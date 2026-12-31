//! The programs in `benches/`, written with the best libraries of Rust, C
//! and C++. `rivals` lists what there is, `rivals map_get hashbrown` runs one, and
//! `rivals versions` lists the libraries.

mod flagship;
mod flagship_http;
mod json;
mod json_files;
mod maps;
mod same_crates;
mod tasks;
mod texts;
mod vectors;
mod verify;

type Race = (&'static str, &'static str, fn());
pub type ArgRace = (&'static str, &'static str, fn(&[String]));

/// The random numbers that the Nozomi programs use.
pub struct Random(pub u64);
impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0
    }
}

fn main() {
    let all: Vec<Race> =
        [json::races(), maps::races(), tasks::races(), texts::races(), vectors::races(), verify::races()].concat();
    let same = same_crates::races("same crates");
    let arg_all: Vec<ArgRace> = [flagship::races(), flagship_http::races(), json_files::races(), same].concat();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let [bench, library, rest @ ..] = args.as_slice() {
        if let Some(race) = all.iter().find(|r| r.0 == bench && r.1 == library) {
            race.2();
            return;
        }
        if let Some(race) = arg_all.iter().find(|r| r.0 == bench && r.1 == library) {
            race.2(rest);
            return;
        }
        std::process::exit(1);
    }

    if args == ["versions"] {
        env!("VERSIONS").split(',').for_each(|library| println!("{library}"));
        return;
    }

    all.iter().for_each(|r| println!("{} {}", r.0, r.1));
    arg_all.iter().for_each(|r| println!("{} {}", r.0, r.1));
}
