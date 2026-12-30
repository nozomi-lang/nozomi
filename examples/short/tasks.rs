// Rust has no tasks of its own, so this needs the crate `tokio`. Its `try_join!` stops the others
// in the same way, and is as short. A task from `tokio::spawn` goes on when nobody waits for it.
use std::time::{Duration, Instant};
use tokio::time::sleep;

async fn load(name: &str, time: Duration) -> Result<(), String> {
    sleep(time).await;

    if name == "prices" {
        return Err(format!("{name}: not found"));
    }

    println!("{name}: here");
    Ok(())
}

#[tokio::main]
async fn main() {
    let start = Instant::now();

    let result = tokio::try_join!(
        load("seats", Duration::from_millis(5)),
        load("prices", Duration::from_millis(200)),
        load("photos", Duration::from_secs(60)),
    );

    if let Err(error) = result {
        println!("{error}");
    }

    println!("waited a minute for the photos: {}", start.elapsed() >= Duration::from_secs(60));
}
