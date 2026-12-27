//! A ray tracer: it follows light backwards, from the camera to where it comes from.
//! It does the same steps as `main.nz`, and draws the same picture.

use std::collections::HashMap;
use std::io::Write;
use std::ops::{Add, Mul, Sub};
use std::sync::Mutex;
use std::thread;

/// How often light can be sent on before it's too little to see.
const BOUNCES: usize = 12;
/// Anything nearer is where the ray starts.
const NEAR: f64 = 0.000001;

/// A place, a direction or a colour.
#[derive(Clone, Copy)]
struct Vec3 {
    x: f64,
    y: f64,
    z: f64,
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
    Z,
}

const fn vec3(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3 { x, y, z }
}

impl Add for Vec3 {
    type Output = Self;

    fn add(self, v: Self) -> Self {
        vec3(self.x + v.x, self.y + v.y, self.z + v.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;

    fn sub(self, v: Self) -> Self {
        vec3(self.x - v.x, self.y - v.y, self.z - v.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;

    fn mul(self, n: f64) -> Self {
        vec3(self.x * n, self.y * n, self.z * n)
    }
}

/// Each part times the same part of the other, as light on a colour.
impl Mul for Vec3 {
    type Output = Self;

    fn mul(self, v: Self) -> Self {
        vec3(self.x * v.x, self.y * v.y, self.z * v.z)
    }
}

impl Vec3 {
    fn dot(self, v: Self) -> f64 {
        self.x * v.x + self.y * v.y + self.z * v.z
    }

    fn cross(self, v: Self) -> Self {
        vec3(self.y * v.z - self.z * v.y, self.z * v.x - self.x * v.z, self.x * v.y - self.y * v.x)
    }

    /// The same direction, with a length of 1.
    fn unit(self) -> Self {
        self * (1.0 / self.dot(self).sqrt())
    }

    /// This direction after a mirror that looks in the direction `normal`.
    fn mirrored(self, normal: Self) -> Self {
        self - normal * (2.0 * self.dot(normal))
    }

    fn min(self, v: Self) -> Self {
        vec3(self.x.min(v.x), self.y.min(v.y), self.z.min(v.z))
    }

    fn max(self, v: Self) -> Self {
        vec3(self.x.max(v.x), self.y.max(v.y), self.z.max(v.z))
    }

    fn along(self, axis: Axis) -> f64 {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z,
        }
    }
}

/// Random numbers, known as SplitMix64. Each row of the picture has its own, so it doesn't
/// matter which processor draws it.
struct Random {
    state: u64,
}

impl Random {
    /// From 0 up to, but not including, 1.
    fn float(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut bits = self.state;
        bits = (bits ^ bits >> 30).wrapping_mul(0xbf58476d1ce4e5b9);
        bits = (bits ^ bits >> 27).wrapping_mul(0x94d049bb133111eb);
        ((bits ^ bits >> 31) >> 11) as f64 / 9007199254740992.0
    }

    /// Any direction, each as likely as the others.
    fn direction(&mut self) -> Vec3 {
        loop {
            let (x, y, z) = (self.float(), self.float(), self.float());
            let v = vec3(x * 2.0 - 1.0, y * 2.0 - 1.0, z * 2.0 - 1.0);
            let square = v.dot(v);

            if square > 0.0001 && square <= 1.0 {
                return v * (1.0 / square.sqrt());
            }
        }
    }
}

/// Light, followed backwards from the camera.
struct Ray {
    from: Vec3,
    /// A direction, with a length of 1.
    to: Vec3,
    /// 1 divided by each part of it, for the boxes of the tree.
    inverse: Vec3,
}

impl Ray {
    fn new(from: Vec3, to: Vec3) -> Self {
        Self { from, to, inverse: vec3(1.0 / to.x, 1.0 / to.y, 1.0 / to.z) }
    }

    fn at(&self, distance: f64) -> Vec3 {
        self.from + self.to * distance
    }
}

struct Shape {
    form: Form,
    /// Its place in the materials of the scene.
    material: usize,
}

enum Form {
    Sphere {
        centre: Vec3,
        radius: f64,
    },
    /// A corner, and the way from there to the other two.
    Triangle {
        corner: Vec3,
        one: Vec3,
        two: Vec3,
    },
}

impl Shape {
    /// How far a ray goes until it hits this, if it does.
    fn distance(&self, ray: &Ray) -> Option<f64> {
        let distance = match self.form {
            Form::Sphere { centre, radius } => {
                let way = centre - ray.from;
                let middle = way.dot(ray.to);
                let square = middle * middle - way.dot(way) + radius * radius;

                if square < 0.0 {
                    return None;
                }

                let half = square.sqrt();
                // The back of it, from the inside.
                if middle - half > NEAR { middle - half } else { middle + half }
            }

            Form::Triangle { corner, one, two } => {
                let across = ray.to.cross(two);
                let scale = 1.0 / one.dot(across);
                let way = ray.from - corner;
                let u = way.dot(across) * scale;

                if !(0.0..=1.0).contains(&u) {
                    return None;
                }

                let up = way.cross(one);
                let v = ray.to.dot(up) * scale;

                if v < 0.0 || u + v > 1.0 {
                    return None;
                }

                two.dot(up) * scale
            }
        };

        (distance > NEAR).then_some(distance)
    }

    /// The direction straight away from it, at a place on it.
    fn normal(&self, place: Vec3) -> Vec3 {
        match self.form {
            Form::Sphere { centre, radius } => (place - centre) * (1.0 / radius),
            Form::Triangle { one, two, .. } => one.cross(two).unit(),
        }
    }

    /// The corners of the smallest box around it.
    fn bounds(&self) -> (Vec3, Vec3) {
        match self.form {
            Form::Sphere { centre, radius } => {
                let half = vec3(radius, radius, radius);
                (centre - half, centre + half)
            }
            Form::Triangle { corner, one, two } => {
                let (second, third) = (corner + one, corner + two);
                (corner.min(second).min(third), corner.max(second).max(third))
            }
        }
    }
}

/// Finds what a ray hits without trying every shape. The shapes are in a tree of boxes: a ray
/// that misses a box misses all that is in it.
struct Tree {
    /// In the order of the tree, so that those next to each other are near each other.
    shapes: Vec<Shape>,
    nodes: Vec<Node>,
    root: usize,
}

struct Node {
    low: Vec3,
    high: Vec3,
    inside: Inside,
}

enum Inside {
    /// The first of the shapes, and the one after the last.
    Shapes(usize, usize),
    /// The half with the lower numbers on the axis is the first.
    Halves(usize, usize, Axis),
}

/// The nearest shape so far.
struct Hit {
    distance: f64,
    shape: usize,
}

impl Hit {
    /// Tries some of the shapes.
    fn look_at(&mut self, shapes: &[Shape], from: usize, to: usize, ray: &Ray) {
        for (i, shape) in shapes.iter().enumerate().take(to).skip(from) {
            let Some(distance) = shape.distance(ray) else { continue };

            // Where two shapes meet, the first of them counts.
            if distance < self.distance || distance == self.distance && i < self.shape {
                *self = Hit { distance, shape: i };
            }
        }
    }
}

/// A shape that has no place in the tree yet.
struct Loose {
    shape: Shape,
    number: usize,
    low: Vec3,
    high: Vec3,
    middle: Vec3,
}

impl Tree {
    fn new(shapes: Vec<Shape>) -> Self {
        let room = vec3(NEAR, NEAR, NEAR);
        let loose = shapes.into_iter().enumerate().map(|(number, shape)| {
            // A little larger, or rounding can put a flat shape just outside of its box.
            let (low, high) = shape.bounds();
            let (low, high) = (low - room, high + room);
            Loose { shape, number, low, high, middle: low + high }
        });
        let mut tree = Self { shapes: Vec::new(), nodes: Vec::new(), root: 0 };
        tree.root = tree.grow(loose.collect());
        tree
    }

    /// Makes a node of these shapes.
    fn grow(&mut self, mut shapes: Vec<Loose>) -> usize {
        let (low, high) = around(&shapes);

        let inside = if shapes.len() <= 2 {
            let from = self.shapes.len();
            self.shapes.extend(shapes.into_iter().map(|loose| loose.shape));
            Inside::Shapes(from, self.shapes.len())
        } else {
            let size = high - low;
            let axis = if size.x > size.y && size.x > size.z {
                Axis::X
            } else if size.y > size.z {
                Axis::Y
            } else {
                Axis::Z
            };
            shapes.sort_unstable_by(|a, b| {
                let order = a.middle.along(axis).total_cmp(&b.middle.along(axis));
                order.then(a.number.cmp(&b.number))
            });
            let rest = shapes.split_off(best_cut(&shapes));
            let first = self.grow(shapes);
            Inside::Halves(first, self.grow(rest), axis)
        };

        self.nodes.push(Node { low, high, inside });
        self.nodes.len() - 1
    }

    /// The nearest shape that a ray hits.
    fn hit(&self, ray: &Ray) -> Option<Hit> {
        let mut best = Hit { distance: f64::INFINITY, shape: 0 };
        self.look(self.root, ray, &mut best);
        (best.distance < f64::INFINITY).then_some(best)
    }

    fn look(&self, node: usize, ray: &Ray, best: &mut Hit) {
        let node = &self.nodes[node];

        if !node.is_hit(ray, best.distance) {
            return;
        }

        match node.inside {
            Inside::Shapes(from, to) => {
                best.look_at(&self.shapes, from, to, ray);
            }

            Inside::Halves(low, high, axis) => {
                // The nearer half first: often nothing in the other one can be nearer then.
                let (first, second) = if ray.to.along(axis) > 0.0 { (low, high) } else { (high, low) };
                self.look(first, ray, best);
                self.look(second, ray, best);
            }
        }
    }
}

impl Node {
    /// Is any part of the box on the way, and nearer than the limit?
    fn is_hit(&self, ray: &Ray, limit: f64) -> bool {
        let one = (self.low - ray.from) * ray.inverse;
        let other = (self.high - ray.from) * ray.inverse;
        let (enter, leave) = (one.min(other), one.max(other));
        let from = enter.x.max(enter.y).max(enter.z).max(0.0);
        let to = leave.x.min(leave.y).min(leave.z).min(limit);
        to - from >= 0.0
    }
}

/// The smallest box around some shapes.
fn around(shapes: &[Loose]) -> (Vec3, Vec3) {
    let first = (shapes[0].low, shapes[0].high);
    shapes.iter().fold(first, |(low, high), shape| (low.min(shape.low), high.max(shape.high)))
}

/// How likely a ray is to hit a box: half of its surface.
fn surface(low: Vec3, high: Vec3) -> f64 {
    let size = high - low;
    size.x * size.y + size.y * size.z + size.z * size.x
}

/// Where to cut a row of shapes in two, so that a ray has the least to look at.
fn best_cut(shapes: &[Loose]) -> usize {
    let last = shapes.len() - 1;
    let mut costs = vec![0.0; shapes.len()];
    let (mut low, mut high) = (shapes[last].low, shapes[last].high);

    for i in (1..shapes.len()).rev() {
        low = low.min(shapes[i].low);
        high = high.max(shapes[i].high);
        costs[i] = surface(low, high) * (shapes.len() - i) as f64;
    }

    let (mut best, mut least) = (1, f64::INFINITY);
    (low, high) = (shapes[0].low, shapes[0].high);

    for i in 1..shapes.len() {
        low = low.min(shapes[i - 1].low);
        high = high.max(shapes[i - 1].high);
        let cost = costs[i] + surface(low, high) * i as f64;

        if cost < least {
            (best, least) = (i, cost);
        }
    }

    best
}

/// The same tree with eight boxes in each node, which are tested at once in `f32`. The shapes
/// stay as they are, so the picture does too.
struct Wide {
    boxes: Vec<Boxes>,
    /// What is in the boxes of each node.
    inside: Vec<[InBox; 8]>,
}

#[derive(Clone, Copy)]
enum InBox {
    Nothing,
    /// The first of the shapes, and the one after the last.
    Shapes(usize, usize),
    More(usize),
}

struct Boxes {
    low: Eight,
    high: Eight,
}

/// Eight places or directions.
#[repr(align(32))]
struct Eight {
    x: [f32; 8],
    y: [f32; 8],
    z: [f32; 8],
}

/// The same ray for all eight.
struct Lanes {
    from: Eight,
    inverse: Eight,
}

impl Eight {
    fn new(places: &[Vec3; 8]) -> Self {
        Self { x: places.map(|v| v.x as f32), y: places.map(|v| v.y as f32), z: places.map(|v| v.z as f32) }
    }
}

impl Boxes {
    /// How far it is to each box, or `INFINITY` where the ray misses it.
    fn distances(&self, ray: &Lanes) -> [f32; 8] {
        let (mut from, mut to) = ([0.0_f32; 8], [f32::INFINITY; 8]);

        for (low, high, start, inverse) in [
            (&self.low.x, &self.high.x, &ray.from.x, &ray.inverse.x),
            (&self.low.y, &self.high.y, &ray.from.y, &ray.inverse.y),
            (&self.low.z, &self.high.z, &ray.from.z, &ray.inverse.z),
        ] {
            for i in 0..8 {
                let one = (low[i] - start[i]) * inverse[i];
                let other = (high[i] - start[i]) * inverse[i];
                from[i] = from[i].max(one.min(other));
                to[i] = to[i].min(one.max(other));
            }
        }

        std::array::from_fn(|i| if from[i] > to[i] { f32::INFINITY } else { from[i] })
    }
}

impl Wide {
    /// The boxes become a little larger, because `f32` is less exact. `camera` is where rays
    /// start that don't start on a shape.
    fn new(tree: &Tree, camera: Vec3) -> Self {
        let all = &tree.nodes[tree.root];
        let numbers = [all.low, all.high, camera].map(|v| v.x.abs().max(v.y.abs()).max(v.z.abs()));
        let largest = numbers.into_iter().fold(0.0, f64::max);
        let mut wide = Self { boxes: Vec::new(), inside: Vec::new() };
        wide.grow(tree, tree.root, largest * 0.000001);
        wide
    }

    /// Makes a node of all that is in a node of the other tree.
    fn grow(&mut self, tree: &Tree, node: usize, room: f64) -> usize {
        let mut parts = vec![node];

        // Opens the largest one until there are eight.
        while parts.len() < 8 {
            let (mut largest, mut halves) = (0.0, None);

            for (i, part) in parts.iter().enumerate() {
                let node = &tree.nodes[*part];

                if let Inside::Halves(low, high, _) = node.inside
                    && surface(node.low, node.high) > largest
                {
                    largest = surface(node.low, node.high);
                    halves = Some((i, low, high));
                }
            }

            let Some((i, low, high)) = halves else { break };
            parts[i] = low;
            parts.push(high);
        }

        let number = self.boxes.len();
        let around = vec3(room, room, room);
        let nowhere = vec3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let (mut lows, mut highs) = ([nowhere; 8], [nowhere; 8]);

        for (i, part) in parts.iter().enumerate() {
            lows[i] = tree.nodes[*part].low - around;
            highs[i] = tree.nodes[*part].high + around;
        }

        self.boxes.push(Boxes { low: Eight::new(&lows), high: Eight::new(&highs) });
        self.inside.push([InBox::Nothing; 8]);

        for (i, part) in parts.into_iter().enumerate() {
            self.inside[number][i] = match tree.nodes[part].inside {
                Inside::Shapes(from, to) => InBox::Shapes(from, to),
                Inside::Halves(..) => InBox::More(self.grow(tree, part, room)),
            };
        }

        number
    }

    /// The nearest shape that a ray hits.
    fn hit(&self, shapes: &[Shape], ray: &Ray) -> Option<Hit> {
        let mut best = Hit { distance: f64::INFINITY, shape: 0 };
        let lanes = Lanes { from: Eight::new(&[ray.from; 8]), inverse: Eight::new(&[ray.inverse; 8]) };
        self.look(0, shapes, ray, &lanes, &mut best);
        (best.distance < f64::INFINITY).then_some(best)
    }

    fn look(&self, node: usize, shapes: &[Shape], ray: &Ray, lanes: &Lanes, best: &mut Hit) {
        let mut distances = self.boxes[node].distances(lanes);

        loop {
            // The nearest box first. After that one it counts as far.
            let nearest = distances.into_iter().fold(f32::INFINITY, f32::min);

            if nearest as f64 >= best.distance {
                return;
            }

            let Some(place) = distances.iter().position(|distance| *distance == nearest) else { return };
            distances[place] = f32::INFINITY;

            match self.inside[node][place] {
                InBox::Nothing => return,
                InBox::Shapes(from, to) => best.look_at(shapes, from, to, ray),
                InBox::More(next) => self.look(next, shapes, ray, lanes, best),
            }
        }
    }
}

enum Material {
    /// Sends light in every direction, as paper does.
    Matte(Vec3),
    /// A mirror with a colour, and how rough it is.
    Metal(Vec3, f64),
    /// How much it bends light: 1.5 for window glass.
    Glass(f64),
    Light(Vec3),
}

impl Material {
    /// Where a ray goes on from a place on this, and what is left of its light. `out` is the
    /// direction straight away from the shape.
    fn scatter(&self, ray: &Ray, place: Vec3, out: Vec3, random: &mut Random) -> Option<(Ray, Vec3)> {
        let is_outside = ray.to.dot(out) < 0.0;
        let normal = if is_outside { out } else { out * -1.0 };

        let (to, colour) = match *self {
            // A little too long is better than a ray along the surface.
            Self::Matte(colour) => (normal * 1.0001 + random.direction(), colour),

            Self::Metal(colour, rough) => {
                let to = ray.to.mirrored(normal) + random.direction() * rough;

                if to.dot(normal) <= 0.0 {
                    return None;
                }

                (to, colour)
            }

            Self::Glass(bend) => {
                let ratio = if is_outside { 1.0 / bend } else { bend };
                let cos = -ray.to.dot(normal);
                let left = 1.0 - ratio * ratio * (1.0 - cos * cos);
                let is_mirror = left < 0.0 || reflected(cos, ratio) > random.float();
                let to = if is_mirror {
                    ray.to.mirrored(normal)
                } else {
                    ray.to * ratio + normal * (ratio * cos - left.sqrt())
                };
                (to, vec3(1.0, 1.0, 1.0))
            }

            Self::Light(_) => return None,
        };

        Some((Ray::new(place, to.unit()), colour))
    }
}

/// The part of the light that glass sends back: more at a flat angle. This is Schlick's
/// formula.
fn reflected(cos: f64, ratio: f64) -> f64 {
    let least = (1.0 - ratio) / (1.0 + ratio);
    let start = least * least;
    let flat = 1.0 - cos;
    let square = flat * flat;
    start + (1.0 - start) * square * square * flat
}

struct Camera {
    from: Vec3,
    /// From there to the middle of the picture, to its right edge and to its upper edge.
    ahead: Vec3,
    right: Vec3,
    up: Vec3,
}

impl Camera {
    /// `wide` is the width of the picture at a distance of 1, which is twice its height.
    fn new(from: Vec3, at: Vec3, wide: f64) -> Self {
        let ahead = (at - from).unit();
        let right = ahead.cross(vec3(0.0, 1.0, 0.0)).unit();
        let up = right.cross(ahead);
        Self { from, ahead, right: right * (wide / 2.0), up: up * (wide / 4.0) }
    }

    /// Through a place in the picture. The middle is 0, and the edges are -1 and 1.
    fn ray(&self, x: f64, y: f64) -> Ray {
        Ray::new(self.from, (self.ahead + self.right * x + self.up * y).unit())
    }
}

/// The light from everywhere else.
struct Sky {
    horizon: Vec3,
    top: Vec3,
    /// Where the sun went down, and its light.
    sun: Vec3,
    glow: Vec3,
}

impl Sky {
    fn light(&self, to: Vec3) -> Vec3 {
        // It gets dark quickly on the way up.
        let part = (to.y * 2.5).clamp(0.0, 1.0).sqrt();
        let near = to.dot(self.sun).max(0.0);
        let square = near * near;
        let fourth = square * square;
        let glow = fourth * fourth * fourth;
        self.horizon * (1.0 - part) + self.top * part + self.glow * glow
    }
}

struct Scene {
    tree: Tree,
    /// The same tree in lanes, if someone wants it.
    wide: Option<Wide>,
    materials: Vec<Material>,
    camera: Camera,
    sky: Sky,
}

impl Scene {
    /// The nearest shape that a ray hits.
    fn hit(&self, ray: &Ray) -> Option<Hit> {
        match &self.wide {
            Some(wide) => wide.hit(&self.tree.shapes, ray),
            None => self.tree.hit(ray),
        }
    }

    /// Reads a text with a thing on each line, and its name and numbers after it.
    fn read(text: &str) -> Result<Self, String> {
        let (mut shapes, mut materials, mut names) = (Vec::new(), Vec::new(), HashMap::new());
        let (mut camera, mut sky) = (None, None);

        for (i, line) in text.lines().enumerate() {
            let words: Vec<&str> = line.split_whitespace().collect();

            if words.is_empty() {
                continue;
            }

            // `sphere` and `triangle` have the name of a material before the numbers.
            let first = if ["camera", "sky"].contains(&words[0]) { 1 } else { 2 };
            let numbers = words
                .iter()
                .skip(first)
                .map(|word| word.parse().map_err(|_| format!("line {}: `{word}` is not a number", i + 1)));
            let n = numbers.collect::<Result<Vec<f64>, String>>()?;
            let at = |i| vec3(n[i], n[i + 1], n[i + 2]);

            match (words[0], n.len()) {
                ("camera", 7) => camera = Some(Camera::new(at(0), at(3), n[6])),
                ("sky", 12) => {
                    sky = Some(Sky { horizon: at(0), top: at(3), sun: at(6).unit(), glow: at(9) });
                }
                ("sphere" | "triangle", count) => {
                    let Some(&material) = names.get(words[1]) else {
                        return Err(format!("line {}: there is no `{}`", i + 1, words[1]));
                    };
                    let form = match count {
                        4 => Form::Sphere { centre: at(0), radius: n[3] },
                        9 => Form::Triangle { corner: at(0), one: at(3) - at(0), two: at(6) - at(0) },
                        _ => return Err(format!("line {}: wrong count of numbers", i + 1)),
                    };
                    shapes.push(Shape { form, material });
                }
                (kind, count) => {
                    let material = match (kind, count) {
                        ("matte", 3) => Material::Matte(at(0)),
                        ("metal", 4) => Material::Metal(at(0), n[3]),
                        ("glass", 1) => Material::Glass(n[0]),
                        ("light", 3) => Material::Light(at(0)),
                        _ => return Err(format!("line {}: what is this?", i + 1)),
                    };
                    names.insert(words[1], materials.len());
                    materials.push(material);
                }
            }
        }

        let (Some(camera), Some(sky)) = (camera, sky) else {
            return Err("a scene needs a camera and a sky".into());
        };

        if shapes.is_empty() {
            return Err("there is nothing in the scene".into());
        }

        Ok(Self { tree: Tree::new(shapes), wide: None, materials, camera, sky })
    }
}

struct Row {
    y: usize,
    pixels: Vec<u8>,
    rays: u64,
}

impl Row {
    fn draw(&mut self, scene: &Scene, width: usize, samples: u32) {
        let mut random = Random { state: self.y as u64 };
        let half = width as f64 / 2.0;

        for x in 0..width {
            let mut sum = vec3(0.0, 0.0, 0.0);

            for _ in 0..samples {
                let across = (x as f64 + random.float()) / half - 1.0;
                let up = 1.0 - (self.y as f64 + random.float()) / (half / 2.0);
                sum = sum + self.follow(scene, scene.camera.ray(across, up), &mut random);
            }

            let light = sum * (1.0 / samples as f64);

            for part in [light.x, light.y, light.z] {
                // The square root is close to how a screen shows light.
                self.pixels.push((part.sqrt().min(1.0) * 255.0 + 0.5) as u8);
            }
        }
    }

    /// The light that comes back along a ray.
    fn follow(&mut self, scene: &Scene, mut ray: Ray, random: &mut Random) -> Vec3 {
        let mut left = vec3(1.0, 1.0, 1.0);

        for _ in 0..BOUNCES {
            self.rays += 1;
            let Some(hit) = scene.hit(&ray) else { return left * scene.sky.light(ray.to) };
            let shape = &scene.tree.shapes[hit.shape];
            let material = &scene.materials[shape.material];

            if let Material::Light(light) = material {
                return left * *light;
            }

            let place = ray.at(hit.distance);
            let Some((next, colour)) = material.scatter(&ray, place, shape.normal(place), random) else { break };
            ray = next;
            left = left * colour;
        }

        vec3(0.0, 0.0, 0.0)
    }
}

/// Draws a scene, and writes the picture as a PPM. The picture is half as high as wide.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut path, mut width, mut samples, mut one_thread, mut lanes) = (None, 1200, 100, false, false);
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        match &*arg {
            "--width" => width = args.next().ok_or("--width needs a number")?.parse()?,
            "--samples" => samples = args.next().ok_or("--samples needs a number")?.parse()?,
            "--one-thread" => one_thread = true,
            "--lanes" => lanes = true,
            _ => path = Some(arg),
        }
    }

    let mut scene = Scene::read(&std::fs::read_to_string(path.ok_or("which scene?")?)?)?;

    if lanes {
        scene.wide = Some(Wide::new(&scene.tree, scene.camera.from));
    }

    let height = width / 2;
    let mut rows: Vec<Row> = (0..height).map(|y| Row { y, pixels: Vec::new(), rays: 0 }).collect();
    let threads = if one_thread { 1 } else { thread::available_parallelism()?.get() };
    let next = Mutex::new(rows.iter_mut());

    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let Some(row) = next.lock().unwrap().next() else { break };
                    row.draw(&scene, width, samples);
                }
            });
        }
    });

    let mut out = std::io::stdout().lock();
    write!(out, "P6\n{width} {height}\n255\n")?;

    for row in &rows {
        out.write_all(&row.pixels)?;
    }

    eprintln!("{} rays", rows.iter().map(|row| row.rays).sum::<u64>());
    Ok(())
}
