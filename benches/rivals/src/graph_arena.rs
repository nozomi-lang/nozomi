//! `benches/graph_arena.rs`, and only the way that it writes its texts is another.

const NONE: u32 = u32::MAX;

struct Node {
    weight: u32,
    label: usize,
    dep1: u32,
    dep2: u32,
    dep3: u32,
}

struct Texts {
    bytes: String,
    starts: Vec<u32>,
}

impl Texts {
    fn new() -> Self {
        Self { bytes: String::new(), starts: vec![0] }
    }

    fn len(&self) -> usize {
        self.starts.len() - 1
    }

    fn push_fmt(&mut self, pkg: u64, module: u64, i: usize) {
        let mut digits = itoa::Buffer::new();
        self.bytes.push_str("pkg_");
        self.bytes.push_str(digits.format(pkg));
        self.bytes.push_str("/mod_");
        self.bytes.push_str(digits.format(module));
        self.bytes.push_str("/sym_");
        self.bytes.push_str(digits.format(i));
        self.starts.push(self.bytes.len() as u32);
    }

    fn get(&self, index: usize) -> &str {
        let from = self.starts[index] as usize;
        let to = self.starts[index + 1] as usize;
        &self.bytes[from..to]
    }
}

pub fn itoa() {
    let count: usize = 300_000;
    let modulus: u64 = 1_000_000_007;
    let mut nodes: Vec<Node> = Vec::new();
    let mut labels = Texts::new();
    let mut state: u64 = 12607;

    for i in 0..count {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let pkg = (state >> 20) % 32;
        let module = (state >> 28) % 64;
        let label = labels.len();
        labels.push_fmt(pkg, module, i);
        let weight = (((state >> 36) % 997) + 1) as u32;

        let (dep1, dep2, dep3) = if i == 0 {
            (NONE, NONE, NONE)
        } else {
            let window = i.min(512);
            let base = i - window;
            let a = (base + ((state >> 16) as usize % window)) as u32;
            let b = (base + ((state >> 29) as usize % window)) as u32;
            let c = (base + ((state >> 42) as usize % window)) as u32;
            (a, if i > 2 { b } else { NONE }, if i > 8 && state % 3 == 0 { c } else { NONE })
        };

        nodes.push(Node { weight, label, dep1, dep2, dep3 });
    }

    let mut costs: Vec<u64> = Vec::with_capacity(count);
    let mut depths: Vec<u32> = Vec::with_capacity(count);
    let mut total_cost: u64 = 0;
    let mut max_depth: u32 = 0;

    for i in 0..count {
        let node = &nodes[i];
        let mut cost = node.weight as u64;
        let mut depth: u32 = 1;

        for dep in [node.dep1, node.dep2, node.dep3] {
            if dep != NONE {
                let idx = nodes[dep as usize].label;
                cost = (cost + costs[idx]) % modulus;
                let d = depths[idx] + 1;
                if d > depth {
                    depth = d;
                }
            }
        }

        costs.push(cost);
        depths.push(depth);
        total_cost = (total_cost + cost) % modulus;
        if depth > max_depth {
            max_depth = depth;
        }
    }

    let mut label_bytes: u64 = 0;
    let mut pkg7_count: u64 = 0;

    for node in &nodes {
        let name = labels.get(node.label);
        label_bytes += name.len() as u64;
        if name.starts_with("pkg_7/") {
            pkg7_count += 1;
        }
    }

    println!("{} {total_cost} {max_depth} {label_bytes} {pkg7_count}", nodes.len());
}
