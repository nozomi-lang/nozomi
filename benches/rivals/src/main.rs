//! The programs in `benches/`, written with the best libraries of Rust, C
//! and C++. `rivals` lists what there is, `rivals map_get hashbrown` runs one, and
//! `rivals versions` lists the libraries.

mod common;
mod flagship;
mod flagship_http;
mod graph_arena;
mod json;
mod json_files;
mod maps;
mod same_crates;
mod tasks;
mod texts;
mod tuned;
mod vectors;
mod verify;

pub use common::{ArgRace, Race, Random};

fn main() {
    let all: Vec<Race> = [
        json::races(),
        maps::races(),
        tasks::races(),
        texts::races(),
        tuned::races(),
        vectors::races(),
        verify::races(),
    ]
    .concat();
    let same = same_crates::races("same crates");
    let arg_all: Vec<ArgRace> =
        [flagship::races(), flagship_http::races(), json_files::races(), tuned::arg_races(), same].concat();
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
