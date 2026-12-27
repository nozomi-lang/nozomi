//! `benches/json_files.nz`: read a whole file into a tree, and write it again.

use crate::ArgRace;
use serde_json::Value;
use simd_json::BorrowedValue;
use simd_json::prelude::*;

type Work = fn(&[String]);

pub fn races() -> Vec<ArgRace> {
    let libraries: [(&str, Work); 4] = [
        ("serde_json", serde_json),
        ("simd-json", simd_json),
        ("simdjson", |args| in_cpp(json_files_simdjson, args)),
        ("yyjson", |args| in_cpp(json_files_yyjson, args)),
    ];
    let files = ["json_canada", "json_citm", "json_gsoc", "json_twitter"];
    files.iter().flat_map(|file| libraries.map(|(library, work)| (*file, library, work))).collect()
}

unsafe extern "C" {
    fn json_files_simdjson(text: *const u8, size: usize, rounds: u32);
    fn json_files_yyjson(text: *const u8, size: usize, rounds: u32);
}

fn in_cpp(work: unsafe extern "C" fn(*const u8, usize, u32), args: &[String]) {
    let (text, rounds) = input(args);
    unsafe { work(text.as_ptr(), text.len(), rounds) }
}

fn input(args: &[String]) -> (String, u32) {
    (std::fs::read_to_string(&args[0]).unwrap(), args[1].parse().unwrap())
}

#[derive(Default)]
struct Sum {
    values: u64,
    numbers: i64,
    bytes: u64,
}

impl Sum {
    fn text(&mut self, text: &str) {
        self.bytes += text.bytes().map(u64::from).sum::<u64>();
    }

    fn number(&mut self, n: f64) {
        let whole = if n.abs() < 512.0 { n * 9007199254740992.0 } else { n };
        self.numbers = self.numbers.wrapping_add(whole as i64);
    }

    fn show(&self) {
        println!("{} {} {}", self.values, self.numbers, self.bytes);
    }

    fn serde(&mut self, value: &Value) {
        self.values += 1;
        match value {
            Value::Null => {}
            Value::Bool(is_true) => self.bytes += u64::from(*is_true),
            Value::Number(n) => self.number(n.as_f64().unwrap()),
            Value::String(text) => self.text(text),
            Value::Array(items) => items.iter().for_each(|item| self.serde(item)),
            Value::Object(fields) => {
                for (name, field) in fields {
                    self.text(name);
                    self.serde(field);
                }
            }
        }
    }

    fn simd(&mut self, value: &BorrowedValue) {
        self.values += 1;
        match value {
            BorrowedValue::Static(value) => match value.as_bool() {
                Some(is_true) => self.bytes += u64::from(is_true),
                None => value.cast_f64().into_iter().for_each(|n| self.number(n)),
            },
            BorrowedValue::String(text) => self.text(text),
            BorrowedValue::Array(items) => items.iter().for_each(|item| self.simd(item)),
            BorrowedValue::Object(fields) => {
                for (name, field) in fields.iter() {
                    self.text(name);
                    self.simd(field);
                }
            }
        }
    }
}

fn show_serde(value: &Value) {
    let mut sum = Sum::default();
    sum.serde(value);
    sum.show();
}

fn serde_json(args: &[String]) {
    let (text, rounds) = input(args);
    let mut value = Value::Null;
    let mut json = String::new();
    for _ in 0..rounds {
        value = serde_json::from_str(&text).unwrap();
        json = value.to_string();
    }
    show_serde(&value);
    show_serde(&serde_json::from_str(&json).unwrap());
}

fn show_simd(value: &BorrowedValue) {
    let mut sum = Sum::default();
    sum.simd(value);
    sum.show();
}

/// It changes the text while it reads, so each round needs a copy.
fn simd_json(args: &[String]) {
    let (text, rounds) = input(args);
    let mut json = String::new();
    for round in 1..=rounds {
        let mut copy = text.as_bytes().to_vec();
        let value = simd_json::to_borrowed_value(&mut copy).unwrap();
        json = value.encode();
        if round == rounds {
            show_simd(&value);
        }
    }
    show_simd(&simd_json::to_borrowed_value(&mut json.into_bytes()).unwrap());
}
