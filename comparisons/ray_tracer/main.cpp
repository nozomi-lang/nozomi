// A ray tracer: it follows light backwards, from the camera to where it comes from.
// It does the same steps as `main.nz`, and draws the same picture.

#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <fstream>
#include <limits>
#include <optional>
#include <print>
#include <sstream>
#include <stdexcept>
#include <string>
#include <thread>
#include <unordered_map>
#include <variant>
#include <vector>

// How often light can be sent on before it's too little to see.
constexpr int BOUNCES = 12;
// Anything nearer is where the ray starts.
constexpr double NEAR = 0.000001;
constexpr double INF = std::numeric_limits<double>::infinity();

enum class Axis { X, Y, Z };

// A place, a direction or a colour.
struct Vec {
    double x, y, z;

    Vec operator+(Vec v) const { return {x + v.x, y + v.y, z + v.z}; }
    Vec operator-(Vec v) const { return {x - v.x, y - v.y, z - v.z}; }
    Vec operator*(double n) const { return {x * n, y * n, z * n}; }
    // Each part times the same part of the other, as light on a colour.
    Vec operator*(Vec v) const { return {x * v.x, y * v.y, z * v.z}; }

    double dot(Vec v) const { return x * v.x + y * v.y + z * v.z; }
    Vec cross(Vec v) const { return {y * v.z - z * v.y, z * v.x - x * v.z, x * v.y - y * v.x}; }
    // The same direction, with a length of 1.
    Vec unit() const { return *this * (1.0 / std::sqrt(dot(*this))); }
    // This direction after a mirror that looks in the direction `normal`.
    Vec mirrored(Vec normal) const { return *this - normal * (2.0 * dot(normal)); }

    Vec min(Vec v) const { return {std::fmin(x, v.x), std::fmin(y, v.y), std::fmin(z, v.z)}; }
    Vec max(Vec v) const { return {std::fmax(x, v.x), std::fmax(y, v.y), std::fmax(z, v.z)}; }
    double along(Axis axis) const { return axis == Axis::X ? x : axis == Axis::Y ? y : z; }
};

// Random numbers, known as SplitMix64. Each row of the picture has its own, so it doesn't
// matter which processor draws it.
struct Random {
    uint64_t state;

    // From 0 up to, but not including, 1.
    double number() {
        state += 0x9e3779b97f4a7c15;
        uint64_t bits = state;
        bits = (bits ^ bits >> 30) * 0xbf58476d1ce4e5b9;
        bits = (bits ^ bits >> 27) * 0x94d049bb133111eb;
        return static_cast<double>((bits ^ bits >> 31) >> 11) / 9007199254740992.0;
    }

    // Any direction, each as likely as the others.
    Vec direction() {
        while (true) {
            // Between braces, the first is made first.
            const Vec v{number() * 2.0 - 1.0, number() * 2.0 - 1.0, number() * 2.0 - 1.0};
            const double square = v.dot(v);
            if (square > 0.0001 && square <= 1.0) return v * (1.0 / std::sqrt(square));
        }
    }
};

// Light, followed backwards from the camera.
struct Ray {
    Vec from;
    // A direction, with a length of 1.
    Vec to;
    // 1 divided by each part of it, for the boxes of the tree.
    Vec inverse;

    Ray(Vec from, Vec to) : from(from), to(to), inverse{1.0 / to.x, 1.0 / to.y, 1.0 / to.z} {}

    Vec at(double distance) const { return from + to * distance; }
};

struct Box {
    Vec low, high;

    Box with(const Box& other) const { return {low.min(other.low), high.max(other.high)}; }

    // How likely a ray is to hit it: half of its surface.
    double surface() const {
        const Vec size = high - low;
        return size.x * size.y + size.y * size.z + size.z * size.x;
    }

    // Is any part of it on the way, and nearer than the limit?
    bool is_hit(const Ray& ray, double limit) const {
        const Vec one = (low - ray.from) * ray.inverse, other = (high - ray.from) * ray.inverse;
        const Vec enter = one.min(other), leave = one.max(other);
        const double from = std::fmax(std::fmax(std::fmax(enter.x, enter.y), enter.z), 0.0);
        const double to = std::fmin(std::fmin(std::fmin(leave.x, leave.y), leave.z), limit);
        return to - from >= 0.0;
    }
};

struct Sphere {
    Vec centre;
    double radius;

    // How far a ray goes until it hits this, or a number that isn't above `NEAR`.
    double distance(const Ray& ray) const {
        const Vec way = centre - ray.from;
        const double middle = way.dot(ray.to);
        const double square = middle * middle - way.dot(way) + radius * radius;
        if (square < 0.0) return 0.0;
        const double half = std::sqrt(square);
        // The back of it, from the inside.
        return middle - half > NEAR ? middle - half : middle + half;
    }

    // The direction straight away from it, at a place on it.
    Vec normal(Vec place) const { return (place - centre) * (1.0 / radius); }

    Box bounds() const {
        const Vec half{radius, radius, radius};
        return {centre - half, centre + half};
    }
};

// A corner, and the way from there to the other two.
struct Triangle {
    Vec corner, one, two;

    double distance(const Ray& ray) const {
        const Vec across = ray.to.cross(two);
        const double scale = 1.0 / one.dot(across);
        const Vec way = ray.from - corner;
        const double u = way.dot(across) * scale;
        if (u < 0.0 || u > 1.0) return 0.0;
        const Vec up = way.cross(one);
        const double v = ray.to.dot(up) * scale;
        if (v < 0.0 || u + v > 1.0) return 0.0;
        return two.dot(up) * scale;
    }

    Vec normal(Vec) const { return one.cross(two).unit(); }

    Box bounds() const {
        const Vec second = corner + one, third = corner + two;
        return {corner.min(second).min(third), corner.max(second).max(third)};
    }
};

struct Shape {
    std::variant<Sphere, Triangle> form;
    // Its place in the materials of the scene.
    size_t material;
};

// The nearest shape so far.
struct Hit {
    double distance;
    size_t shape;
};

// Finds what a ray hits without trying every shape. The shapes are in a tree of boxes: a ray
// that misses a box misses all that is in it.
class Tree {
    struct Node {
        Box box;
        // The first of the shapes, and the one after the last. In a node with two halves they
        // are nodes, and the half with the lower numbers on the axis is the first.
        size_t from, to;
        std::optional<Axis> axis;
    };

    // A shape that has no place in the tree yet.
    struct Loose {
        Shape shape;
        size_t number;
        Box box;
        Vec middle;
    };

    std::vector<Node> nodes;
    size_t root;

    // Makes a node of these shapes.
    size_t grow(std::vector<Loose> loose) {
        Box box = loose[0].box;
        for (const Loose& one : loose) box = box.with(one.box);

        if (loose.size() <= 2) {
            const size_t from = shapes.size();
            for (const Loose& one : loose) shapes.push_back(one.shape);
            nodes.push_back({box, from, shapes.size(), {}});
        } else {
            const Vec size = box.high - box.low;
            const Axis axis = size.x > size.y && size.x > size.z ? Axis::X : size.y > size.z ? Axis::Y : Axis::Z;
            std::ranges::sort(loose, [axis](const Loose& a, const Loose& b) {
                const double x = a.middle.along(axis), y = b.middle.along(axis);
                return x < y || (x == y && a.number < b.number);
            });
            const auto cut = loose.begin() + static_cast<std::ptrdiff_t>(best_cut(loose));
            std::vector<Loose> rest(cut, loose.end());
            loose.erase(cut, loose.end());
            const size_t first = grow(std::move(loose));
            const size_t second = grow(std::move(rest));
            nodes.push_back({box, first, second, axis});
        }

        return nodes.size() - 1;
    }

    // Where to cut a row of shapes in two, so that a ray has the least to look at.
    static size_t best_cut(const std::vector<Loose>& loose) {
        const size_t count = loose.size();
        std::vector<double> costs(count);
        Box box = loose[count - 1].box;

        for (size_t i = count - 1; i > 0; --i) {
            box = box.with(loose[i].box);
            costs[i] = box.surface() * static_cast<double>(count - i);
        }

        size_t best = 1;
        double least = INF;
        box = loose[0].box;

        for (size_t i = 1; i < count; ++i) {
            box = box.with(loose[i - 1].box);
            const double cost = costs[i] + box.surface() * static_cast<double>(i);

            if (cost < least) {
                best = i;
                least = cost;
            }
        }

        return best;
    }

    void look(size_t at, const Ray& ray, Hit& best) const {
        const Node& node = nodes[at];
        if (!node.box.is_hit(ray, best.distance)) return;

        if (node.axis) {
            // The nearer half first: often nothing in the other one can be nearer then.
            const bool is_up = ray.to.along(*node.axis) > 0.0;
            look(is_up ? node.from : node.to, ray, best);
            look(is_up ? node.to : node.from, ray, best);
            return;
        }

        for (size_t i = node.from; i < node.to; ++i) {
            const double distance = std::visit([&](const auto& form) { return form.distance(ray); }, shapes[i].form);
            // Where two shapes meet, the first of them counts.
            if (distance > NEAR && (distance < best.distance || (distance == best.distance && i < best.shape))) {
                best = {distance, i};
            }
        }
    }

public:
    // In the order of the tree, so that those next to each other are near each other.
    std::vector<Shape> shapes;

    explicit Tree(const std::vector<Shape>& all) {
        std::vector<Loose> loose;
        const Vec room{NEAR, NEAR, NEAR};
        for (const Shape& shape : all) {
            // A little larger, or rounding can put a flat shape just outside of its box.
            Box box = std::visit([](const auto& form) { return form.bounds(); }, shape.form);
            box = {box.low - room, box.high + room};
            loose.push_back({shape, loose.size(), box, box.low + box.high});
        }
        root = grow(std::move(loose));
    }

    // The nearest shape that a ray hits.
    std::optional<Hit> hit(const Ray& ray) const {
        Hit best{INF, 0};
        look(root, ray, best);
        return best.distance < INF ? std::optional(best) : std::nullopt;
    }
};

struct Scattered {
    Ray ray;
    // What is left of the light.
    Vec colour;
};

// Sends light in every direction, as paper does.
struct Matte {
    Vec colour;

    std::optional<Scattered> scatter(const Ray&, Vec place, Vec normal, bool, Random& random) const {
        // A little too long is better than a ray along the surface.
        return Scattered{{place, (normal * 1.0001 + random.direction()).unit()}, colour};
    }
};

// A mirror with a colour, and how rough it is.
struct Metal {
    Vec colour;
    double rough;

    std::optional<Scattered> scatter(const Ray& ray, Vec place, Vec normal, bool, Random& random) const {
        const Vec to = ray.to.mirrored(normal) + random.direction() * rough;
        if (to.dot(normal) <= 0.0) return std::nullopt;
        return Scattered{{place, to.unit()}, colour};
    }
};

// How much it bends light: 1.5 for window glass.
struct Glass {
    double bend;

    // The part of the light that glass sends back: more at a flat angle. This is Schlick's
    // formula.
    static double reflected(double cos, double ratio) {
        const double least = (1.0 - ratio) / (1.0 + ratio);
        const double start = least * least;
        const double flat = 1.0 - cos;
        const double square = flat * flat;
        return start + (1.0 - start) * square * square * flat;
    }

    std::optional<Scattered> scatter(const Ray& ray, Vec place, Vec normal, bool is_outside, Random& random) const {
        const double ratio = is_outside ? 1.0 / bend : bend;
        const double cos = -ray.to.dot(normal);
        const double left = 1.0 - ratio * ratio * (1.0 - cos * cos);
        const bool is_mirror = left < 0.0 || reflected(cos, ratio) > random.number();
        const Vec to = is_mirror ? ray.to.mirrored(normal) : ray.to * ratio + normal * (ratio * cos - std::sqrt(left));
        return Scattered{{place, to.unit()}, {1.0, 1.0, 1.0}};
    }
};

struct Light {
    Vec light;

    std::optional<Scattered> scatter(const Ray&, Vec, Vec, bool, Random&) const { return std::nullopt; }
};

using Material = std::variant<Matte, Metal, Glass, Light>;

struct Camera {
    Vec from;
    // From there to the middle of the picture, to its right edge and to its upper edge.
    Vec ahead, right, up;

    // `wide` is the width of the picture at a distance of 1, which is twice its height.
    Camera(Vec from, Vec at, double wide) : from(from), ahead((at - from).unit()) {
        const Vec side = ahead.cross({0.0, 1.0, 0.0}).unit();
        right = side * (wide / 2.0);
        up = side.cross(ahead) * (wide / 4.0);
    }

    // Through a place in the picture. The middle is 0, and the edges are -1 and 1.
    Ray ray(double x, double y) const { return {from, (ahead + right * x + up * y).unit()}; }
};

// The light from everywhere else.
struct Sky {
    Vec horizon, top;
    // Where the sun went down, and its light.
    Vec sun, glow;

    Vec light(Vec to) const {
        // It gets dark quickly on the way up.
        const double part = std::sqrt(std::fmin(std::fmax(to.y * 2.5, 0.0), 1.0));
        const double near = std::fmax(to.dot(sun), 0.0);
        const double square = near * near;
        const double fourth = square * square;
        const double strength = fourth * fourth * fourth;
        return horizon * (1.0 - part) + top * part + glow * strength;
    }
};

struct Scene {
    Tree tree;
    std::vector<Material> materials;
    Camera camera;
    Sky sky;

    // Reads a text with a thing on each line, and its name and numbers after it.
    static Scene read(const std::string& path) {
        std::ifstream file(path);
        if (!file) throw std::runtime_error("can't read " + path);

        std::vector<Shape> shapes;
        std::vector<Material> materials;
        std::unordered_map<std::string, size_t> names;
        std::optional<Camera> camera;
        std::optional<Sky> sky;
        size_t number = 0;

        for (std::string line; std::getline(file, line);) {
            ++number;
            const auto wrong = [&](const std::string& what) {
                return std::runtime_error("line " + std::to_string(number) + ": " + what);
            };
            std::istringstream words(line);
            std::string kind, name;
            if (!(words >> kind)) continue;

            // `sphere` and `triangle` have the name of a material before the numbers.
            if (kind != "camera" && kind != "sky") words >> name;
            std::vector<double> n;
            for (std::string word; words >> word;) {
                size_t end = 0;
                try {
                    n.push_back(std::stod(word, &end));
                } catch (const std::logic_error&) {
                }
                if (end != word.size()) throw wrong("`" + word + "` is not a number");
            }

            const size_t count = n.size();
            const auto at = [&](size_t i) { return Vec{n[i], n[i + 1], n[i + 2]}; };

            if (kind == "camera" && count == 7) {
                camera = Camera(at(0), at(3), n[6]);
            } else if (kind == "sky" && count == 12) {
                sky = Sky{at(0), at(3), at(6).unit(), at(9)};
            } else if (kind == "sphere" || kind == "triangle") {
                const auto material = names.find(name);
                if (material == names.end()) throw wrong("there is no `" + name + "`");
                if (count == 4) {
                    shapes.push_back({Sphere{at(0), n[3]}, material->second});
                } else if (count == 9) {
                    shapes.push_back({Triangle{at(0), at(3) - at(0), at(6) - at(0)}, material->second});
                } else {
                    throw wrong("wrong count of numbers");
                }
            } else {
                names[name] = materials.size();
                if (kind == "matte" && count == 3) {
                    materials.push_back(Matte{at(0)});
                } else if (kind == "metal" && count == 4) {
                    materials.push_back(Metal{at(0), n[3]});
                } else if (kind == "glass" && count == 1) {
                    materials.push_back(Glass{n[0]});
                } else if (kind == "light" && count == 3) {
                    materials.push_back(Light{at(0)});
                } else {
                    throw wrong("what is this?");
                }
            }
        }

        if (!camera || !sky) throw std::runtime_error("a scene needs a camera and a sky");
        if (shapes.empty()) throw std::runtime_error("there is nothing in the scene");
        return {Tree(shapes), std::move(materials), *camera, *sky};
    }
};

struct Row {
    size_t y;
    std::vector<uint8_t> pixels;
    uint64_t rays = 0;

    void draw(const Scene& scene, size_t width, uint32_t samples) {
        Random random{y};
        const double half = static_cast<double>(width) / 2.0;

        for (size_t x = 0; x < width; ++x) {
            Vec sum{0.0, 0.0, 0.0};

            for (uint32_t i = 0; i < samples; ++i) {
                const double across = (static_cast<double>(x) + random.number()) / half - 1.0;
                const double up = 1.0 - (static_cast<double>(y) + random.number()) / (half / 2.0);
                sum = sum + follow(scene, scene.camera.ray(across, up), random);
            }

            const Vec light = sum * (1.0 / samples);

            for (const double part : {light.x, light.y, light.z}) {
                // The square root is close to how a screen shows light.
                pixels.push_back(static_cast<uint8_t>(std::fmin(std::sqrt(part), 1.0) * 255.0 + 0.5));
            }
        }
    }

    // The light that comes back along a ray.
    Vec follow(const Scene& scene, Ray ray, Random& random) {
        Vec left{1.0, 1.0, 1.0};

        for (int bounce = 0; bounce < BOUNCES; ++bounce) {
            ++rays;
            const std::optional<Hit> hit = scene.tree.hit(ray);
            if (!hit) return left * scene.sky.light(ray.to);

            const Shape& shape = scene.tree.shapes[hit->shape];
            const Material& material = scene.materials[shape.material];
            if (const Light* light = std::get_if<Light>(&material)) return left * light->light;

            const Vec place = ray.at(hit->distance);
            // The direction straight away from the shape, on the side that the ray came from.
            const Vec out = std::visit([&](const auto& form) { return form.normal(place); }, shape.form);
            const bool is_outside = ray.to.dot(out) < 0.0;
            const Vec normal = is_outside ? out : out * -1.0;
            const std::optional<Scattered> next =
                std::visit([&](const auto& one) { return one.scatter(ray, place, normal, is_outside, random); }, material);
            if (!next) break;
            ray = next->ray;
            left = left * next->colour;
        }

        return {0.0, 0.0, 0.0};
    }
};

// Draws a scene, and writes the picture as a PPM. The picture is half as high as wide.
int main(int count, char** args) try {
    std::string path;
    size_t width = 1200;
    uint32_t samples = 100;
    size_t threads = std::max(1u, std::thread::hardware_concurrency());

    for (int i = 1; i < count; ++i) {
        const std::string arg = args[i];
        if (arg == "--width" && i + 1 < count) {
            width = std::stoul(args[++i]);
        } else if (arg == "--samples" && i + 1 < count) {
            samples = static_cast<uint32_t>(std::stoul(args[++i]));
        } else if (arg == "--one-thread") {
            threads = 1;
        } else {
            path = arg;
        }
    }

    const Scene scene = Scene::read(path);
    const size_t height = width / 2;
    std::vector<Row> rows(height);
    for (size_t y = 0; y < height; ++y) rows[y].y = y;

    std::atomic<size_t> next = 0;
    {
        std::vector<std::jthread> workers;
        for (size_t i = 0; i < threads; ++i) {
            workers.emplace_back([&] {
                for (size_t y; (y = next.fetch_add(1, std::memory_order_relaxed)) < height;) {
                    rows[y].draw(scene, width, samples);
                }
            });
        }
    }

    uint64_t rays = 0;
    std::print("P6\n{} {}\n255\n", width, height);
    for (const Row& row : rows) {
        std::fwrite(row.pixels.data(), 1, row.pixels.size(), stdout);
        rays += row.rays;
    }
    std::println(stderr, "{} rays", rays);
} catch (const std::exception& error) {
    std::println(stderr, "error: {}", error.what());
    return 1;
}
