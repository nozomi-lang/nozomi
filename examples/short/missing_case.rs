// Rust finds this too, in the same way.
enum Parcel {
    Ordered,
    Sent(String),
    Delivered,
    Lost,
}

fn status(parcel: &Parcel) -> String {
    match parcel {
        Parcel::Ordered => "We are packing it.".to_string(),
        Parcel::Sent(number) => format!("It is on the way: {number}"),
        Parcel::Delivered => "It has arrived.".to_string(),
    }
}

fn main() {
    println!("{}", status(&Parcel::Sent("JP-4711".to_string())));
}
