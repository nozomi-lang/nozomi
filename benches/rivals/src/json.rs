use crate::Race;
use serde_json::Value;

pub fn races() -> Vec<Race> {
    vec![
        ("json", "serde_json", read),
        ("json", "simdjson", || simdjson(json_read)),
        ("json_write", "serde_json", write),
        ("json_write", "simdjson", || simdjson(json_write)),
    ]
}

unsafe extern "C" {
    fn json_read(text: *const u8, size: usize);
    fn json_write(text: *const u8, size: usize);
}

fn simdjson(work: unsafe extern "C" fn(*const u8, usize)) {
    let text = sample(5000);
    unsafe { work(text.as_ptr(), text.len()) }
}

/// The random numbers of `json.nz`.
struct Random(u32);
impl Random {
    fn next(&mut self, below: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1103515245).wrapping_add(12345);
        (self.0 >> 16) % below
    }
}

/// The text of `json.nz`. The names in it are in alphabetical order, so a
/// `serde_json::Map`, which sorts them, writes the same text as Nozomi's Map.
fn sample(size: u32) -> String {
    let words = ["the", "river", "runs", "past", "a", "small", "wooden", "house", "and", "never", "stops", "café"];
    let mut random = Random(7);
    let mut text = String::from("[");
    for i in 0..size {
        let mut post = String::new();
        for _ in 0..random.next(40) {
            post.push_str(words[random.next(12) as usize]);
            post.push_str(if random.next(60) == 0 { "\\n" } else { " " });
        }
        let tags: Vec<String> =
            (0..random.next(5)).map(|_| format!("\"{}\"", words[random.next(12) as usize])).collect();
        let boss = match random.next(3) {
            0 => "null".to_string(),
            _ => format!(r#""{} \"{i}\"""#, words[random.next(12) as usize]),
        };
        if i > 0 {
            text.push(',');
        }
        let mut n = |below| random.next(below);
        text.push_str(&format!(
            r#"
  {{
    "active": {},
    "balance": {}.{},
    "boss": {boss},
    "id": {},
    "place": {{
      "lat": {}.{}{},
      "long": -{}.{}{}
    }},
    "post": "{post}",
    "scores": [{}, {}, {}],
    "tags": [{}]
  }}"#,
            n(2) == 0,
            n(100000),
            1 + n(9),
            n(100000000),
            n(90),
            1000 + n(1000),
            1 + n(9),
            n(180),
            1000 + n(1000),
            1 + n(9),
            n(100),
            n(1000),
            n(10000),
            tags.join(", ")
        ));
    }
    text.push_str("\n]\n");
    text
}

fn read() {
    let text = sample(5000);
    let mut json = String::new();
    for round in 0..40 {
        let value: Value = serde_json::from_str(&text).unwrap();
        if round == 39 {
            json = value.to_string();
        }
    }
    print(&text, &json);
}

fn write() {
    let text = sample(5000);
    let value: Value = serde_json::from_str(&text).unwrap();
    let mut json = String::new();
    for _ in 0..100 {
        json = value.to_string();
    }
    print(&text, &json);
}

fn print(text: &str, json: &str) {
    let sum = json.bytes().fold(0u64, |sum, byte| sum.wrapping_mul(31).wrapping_add(byte.into()));
    println!("{} {} {sum}", text.len(), json.len());
}
