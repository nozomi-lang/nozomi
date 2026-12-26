struct World {
    cells: Vec<Vec<bool>>,
    width: usize,
    height: usize,
}

impl World {
    fn neighbors(&self, y: usize, x: usize) -> usize {
        let mut count = 0usize;
        let top = y.saturating_sub(1);
        let left = x.saturating_sub(1);
        let bottom = self.height.min(y + 2);
        let right = self.width.min(x + 2);
        for row in top..bottom {
            for col in left..right {
                if row == y && col == x {
                    continue;
                }
                if self.cells[row][col] {
                    count += 1;
                }
            }
        }
        count
    }

    fn step(&mut self) {
        let mut next = self.cells.clone();
        for y in 0..self.height {
            for x in 0..self.width {
                let n = self.neighbors(y, x);
                next[y][x] = n == 3 || (self.cells[y][x] && n == 2);
            }
        }
        self.cells = next;
    }
}

fn main() {
    let size = 800usize;
    let mut cells = Vec::new();
    for y in 0..size {
        let mut row = Vec::new();
        for x in 0..size {
            row.push((x * 17 + y * 31 + x * y) % 7 < 3);
        }
        cells.push(row);
    }
    let mut world = World { width: size, height: size, cells };
    for _ in 0..5usize {
        world.step();
    }
    let mut total = 0usize;
    for row in &world.cells {
        for &cell in row {
            if cell {
                total += 1;
            }
        }
    }
    println!("{total}");
}
