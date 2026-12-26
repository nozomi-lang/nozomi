struct Node {
    key: u32,
    left: u32,
    right: u32,
}

fn add(nodes: &mut Vec<Node>, node: Node) -> u32 {
    nodes.push(node);
    (nodes.len() - 1) as u32
}

fn grow(nodes: &mut Vec<Node>, depth: u32) -> u32 {
    let (left, right) = if depth == 2 {
        let left = add(nodes, Node { key: 1, left: u32::MAX, right: u32::MAX });
        let right = add(nodes, Node { key: 1, left: u32::MAX, right: u32::MAX });
        (left, right)
    } else {
        (grow(nodes, depth - 1), grow(nodes, depth - 1))
    };
    add(nodes, Node { key: depth, left, right })
}

fn sum(nodes: &[Node], at: u32) -> u64 {
    let node = &nodes[at as usize];
    let mut total = node.key as u64;
    if node.left != u32::MAX {
        total += sum(nodes, node.left);
    }
    if node.right != u32::MAX {
        total += sum(nodes, node.right);
    }
    total
}

fn main() {
    let mut nodes = Vec::new();
    let root = grow(&mut nodes, 22);
    println!("{}", sum(&nodes, root));
}
