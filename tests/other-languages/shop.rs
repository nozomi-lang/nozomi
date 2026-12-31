#[derive(Debug, Clone)]
struct Item {
    name: String,
    price: u32,
}

fn total(items: &Vec<Item>) -> u32 {
    let mut sum = 0;
    for item in items {
        sum += item.price;
    }
    sum
}

fn size(n: u32) -> String {
    match n {
        0 => "none".to_string(),
        1 | 2 => String::from("few"),
        _ => format!("many ({})", n),
    }
}

fn main() {
    let items = vec![
        Item { name: "tea".to_string(), price: 3 },
        Item { name: String::from("cake"), price: 5 },
    ];
    let sum = total(&items);
    if sum > 5 {
        println!("{} items cost {}", items.len(), sum);
    } else {
        println!("cheap");
    }
    println!("{}, {}", size(sum), items[0].name);
}
