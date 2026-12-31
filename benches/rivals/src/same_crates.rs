//! The programs of `benches/crates`, with the same crates.

use serde::Deserialize;
use std::collections::HashMap;
use std::error::Error;
use tokio::sync::{mpsc, oneshot};

pub fn races(who: &'static str) -> Vec<crate::ArgRace> {
    vec![("sales", who, |args| sales(&args[0]).unwrap()), ("talk", who, |_| talk()), ("tiny_pi", who, |_| tiny_pi())]
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct Sale {
    time: u64,
    city: String,
    kind: String,
    cents: u32,
    rating: f64,
}

#[derive(Default)]
struct Total {
    count: u64,
    cents: u64,
    rating: f64,
}

fn sales(path: &str) -> Result<(), Box<dyn Error>> {
    let mut file = csv::Reader::from_path(path)?;
    let mut totals: HashMap<String, Total> = HashMap::new();

    for row in file.deserialize() {
        let sale: Sale = row?;
        let total = totals.entry(sale.city).or_default();
        total.count += 1;
        total.cents += u64::from(sale.cents);
        total.rating += sale.rating;
    }

    let mut all: Vec<_> = totals.into_iter().collect();
    all.sort_by(|a, b| a.0.cmp(&b.0));

    for (city, total) in all {
        println!("{city:<12} {:>8} {:>14} {:.2}", total.count, total.cents, total.rating / total.count as f64);
    }

    Ok(())
}

struct Question {
    text: String,
    numbers: Vec<u64>,
    answer: oneshot::Sender<Answer>,
}

struct Answer {
    text: String,
    sum: u64,
}

async fn answer_all(mut questions: mpsc::Receiver<Question>) {
    while let Some(question) = questions.recv().await {
        let sum = question.numbers.iter().sum();
        let _ = question.answer.send(Answer { text: question.text, sum });
    }
}

async fn ask(send: mpsc::Sender<Question>, from: u64, count: u64) -> u64 {
    let mut total = 0;

    for n in from..from + count {
        let (answer, get) = oneshot::channel();
        let question = Question { text: format!("question {n}"), numbers: vec![n, n + 1, n + 2], answer };
        let _ = send.send(question).await;
        let Ok(given) = get.await else { return total };
        total += given.sum + given.text.len() as u64;
    }

    total
}

#[tokio::main]
async fn talk() {
    let count = 20_000;
    let (send, questions) = mpsc::channel(100);
    tokio::spawn(answer_all(questions));
    let asking: Vec<_> = (0..64).map(|n| tokio::spawn(ask(send.clone(), n * count, count))).collect();
    drop(send);
    let mut total = 0;

    for one in asking {
        total += one.await.unwrap();
    }

    println!("{total}");
}

/// How many random points of a square are in its circle.
fn tiny_pi() {
    let count = 100_000_000u64;
    let mut rng = fastrand::Rng::with_seed(7);
    let mut inside = 0u64;

    for _ in 0..count {
        let (x, y) = (rng.f64(), rng.f64());

        if x * x + y * y <= 1.0 {
            inside += 1;
        }
    }

    println!("{}", 4.0 * inside as f64 / count as f64);
}
