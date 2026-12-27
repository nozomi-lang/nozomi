// A ray tracer: it follows light backwards, from the camera to where it comes from.
// It does the same steps as `main.nz`, and draws the same picture.
//
// On some processors, Go makes one step of `a*b + c`, which rounds in another way. A
// `float64` around the product stops that.
package main

import (
	"bufio"
	"cmp"
	"flag"
	"fmt"
	"math"
	"os"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
)

// How often light can be sent on before it's too little to see.
const bounces = 12

// Anything nearer is where the ray starts.
const nearest = 0.000001

type axis uint8

const (
	axisX axis = iota
	axisY
	axisZ
)

// A place, a direction or a colour.
type vec struct{ x, y, z float64 }

func (a vec) plus(b vec) vec      { return vec{a.x + b.x, a.y + b.y, a.z + b.z} }
func (a vec) minus(b vec) vec     { return vec{a.x - b.x, a.y - b.y, a.z - b.z} }
func (a vec) times(n float64) vec { return vec{float64(a.x * n), float64(a.y * n), float64(a.z * n)} }

// Each part times the same part of the other, as light on a colour.
func (a vec) on(b vec) vec { return vec{float64(a.x * b.x), float64(a.y * b.y), float64(a.z * b.z)} }

func (a vec) dot(b vec) float64 { return float64(a.x*b.x) + float64(a.y*b.y) + float64(a.z*b.z) }

func (a vec) cross(b vec) vec {
	return vec{
		float64(a.y*b.z) - float64(a.z*b.y),
		float64(a.z*b.x) - float64(a.x*b.z),
		float64(a.x*b.y) - float64(a.y*b.x),
	}
}

// The same direction, with a length of 1.
func (a vec) unit() vec { return a.times(1 / math.Sqrt(a.dot(a))) }

// This direction after a mirror that looks in the direction `normal`.
func (a vec) mirrored(normal vec) vec { return a.minus(normal.times(2 * a.dot(normal))) }

func (a vec) min(b vec) vec { return vec{min(a.x, b.x), min(a.y, b.y), min(a.z, b.z)} }
func (a vec) max(b vec) vec { return vec{max(a.x, b.x), max(a.y, b.y), max(a.z, b.z)} }

func (a vec) along(way axis) float64 {
	switch way {
	case axisX:
		return a.x
	case axisY:
		return a.y
	default:
		return a.z
	}
}

// Random numbers, known as SplitMix64. Each row of the picture has its own, so it doesn't
// matter which processor draws it.
type random struct{ state uint64 }

// From 0 up to, but not including, 1.
func (r *random) float() float64 {
	r.state += 0x9e3779b97f4a7c15
	bits := r.state
	bits = (bits ^ bits>>30) * 0xbf58476d1ce4e5b9
	bits = (bits ^ bits>>27) * 0x94d049bb133111eb
	return float64((bits^bits>>31)>>11) / 9007199254740992
}

// Any direction, each as likely as the others.
func (r *random) direction() vec {
	for {
		x, y, z := r.float(), r.float(), r.float()
		v := vec{float64(x*2) - 1, float64(y*2) - 1, float64(z*2) - 1}
		square := v.dot(v)
		if square > 0.0001 && square <= 1 {
			return v.times(1 / math.Sqrt(square))
		}
	}
}

// Light, followed backwards from the camera.
type ray struct {
	from vec
	// A direction, with a length of 1.
	to vec
	// 1 divided by each part of it, for the boxes of the tree.
	inverse vec
}

func newRay(from, to vec) ray { return ray{from, to, vec{1 / to.x, 1 / to.y, 1 / to.z}} }

func (r *ray) at(distance float64) vec { return r.from.plus(r.to.times(distance)) }

type box struct{ low, high vec }

func (b box) with(other box) box { return box{b.low.min(other.low), b.high.max(other.high)} }

// How likely a ray is to hit it: half of its surface.
func (b box) surface() float64 {
	size := b.high.minus(b.low)
	return float64(size.x*size.y) + float64(size.y*size.z) + float64(size.z*size.x)
}

// Is any part of it on the way, and nearer than the limit?
func (b *box) isHit(r *ray, limit float64) bool {
	one := b.low.minus(r.from).on(r.inverse)
	other := b.high.minus(r.from).on(r.inverse)
	enter, leave := one.min(other), one.max(other)
	return min(leave.x, leave.y, leave.z, limit)-max(enter.x, enter.y, enter.z, 0) >= 0
}

type form interface {
	// How far a ray goes until it hits this, if it does.
	distance(r *ray) (float64, bool)
	// The direction straight away from it, at a place on it.
	normal(place vec) vec
	// The smallest box around it.
	bounds() box
}

type sphere struct {
	centre vec
	radius float64
}

func (s *sphere) distance(r *ray) (float64, bool) {
	way := s.centre.minus(r.from)
	middle := way.dot(r.to)
	square := float64(middle*middle) - way.dot(way) + float64(s.radius*s.radius)
	if square < 0 {
		return 0, false
	}
	half := math.Sqrt(square)
	distance := middle - half
	if distance <= nearest {
		// The back of it, from the inside.
		distance = middle + half
	}
	return distance, distance > nearest
}

func (s *sphere) normal(place vec) vec { return place.minus(s.centre).times(1 / s.radius) }

func (s *sphere) bounds() box {
	half := vec{s.radius, s.radius, s.radius}
	return box{s.centre.minus(half), s.centre.plus(half)}
}

// A corner, and the way from there to the other two.
type triangle struct{ corner, one, two vec }

func (t *triangle) distance(r *ray) (float64, bool) {
	across := r.to.cross(t.two)
	scale := 1 / t.one.dot(across)
	way := r.from.minus(t.corner)
	u := float64(way.dot(across) * scale)
	if u < 0 || u > 1 {
		return 0, false
	}
	up := way.cross(t.one)
	v := float64(r.to.dot(up) * scale)
	if v < 0 || u+v > 1 {
		return 0, false
	}
	distance := float64(t.two.dot(up) * scale)
	return distance, distance > nearest
}

func (t *triangle) normal(vec) vec { return t.one.cross(t.two).unit() }

func (t *triangle) bounds() box {
	second, third := t.corner.plus(t.one), t.corner.plus(t.two)
	return box{t.corner.min(second).min(third), t.corner.max(second).max(third)}
}

type shape struct {
	form form
	// Its place in the materials of the scene.
	material int
}

// Finds what a ray hits without trying every shape. The shapes are in a tree of boxes: a ray
// that misses a box misses all that is in it.
type tree struct {
	// In the order of the tree, so that those next to each other are near each other.
	shapes []shape
	nodes  []node
	root   int
}

type node struct {
	box box
	// The first of the shapes, and the one after the last. In a node with two halves they
	// are nodes, and the half with the lower numbers on the axis is the first.
	from, to int
	isHalves bool
	axis     axis
}

// The nearest shape so far.
type hit struct {
	distance float64
	shape    int
}

// A shape that has no place in the tree yet.
type loose struct {
	shape  shape
	number int
	box    box
	middle vec
}

func newTree(shapes []shape) *tree {
	all := make([]loose, len(shapes))
	room := vec{nearest, nearest, nearest}
	for i, one := range shapes {
		// A little larger, or rounding can put a flat shape just outside of its box.
		box := one.form.bounds()
		box.low, box.high = box.low.minus(room), box.high.plus(room)
		all[i] = loose{one, i, box, box.low.plus(box.high)}
	}
	t := &tree{}
	t.root = t.grow(all)
	return t
}

// Makes a node of these shapes.
func (t *tree) grow(shapes []loose) int {
	around := shapes[0].box
	for _, one := range shapes {
		around = around.with(one.box)
	}

	if len(shapes) <= 2 {
		from := len(t.shapes)
		for _, one := range shapes {
			t.shapes = append(t.shapes, one.shape)
		}
		t.nodes = append(t.nodes, node{box: around, from: from, to: len(t.shapes)})
		return len(t.nodes) - 1
	}

	size := around.high.minus(around.low)
	way := axisZ
	if size.x > size.y && size.x > size.z {
		way = axisX
	} else if size.y > size.z {
		way = axisY
	}
	slices.SortFunc(shapes, func(a, b loose) int {
		return cmp.Or(cmp.Compare(a.middle.along(way), b.middle.along(way)), cmp.Compare(a.number, b.number))
	})
	cut := bestCut(shapes)
	first := t.grow(shapes[:cut])
	second := t.grow(shapes[cut:])
	t.nodes = append(t.nodes, node{around, first, second, true, way})
	return len(t.nodes) - 1
}

// Where to cut a row of shapes in two, so that a ray has the least to look at.
func bestCut(shapes []loose) int {
	count := len(shapes)
	costs := make([]float64, count)
	around := shapes[count-1].box
	for i := count - 1; i > 0; i-- {
		around = around.with(shapes[i].box)
		costs[i] = float64(around.surface() * float64(count-i))
	}

	best, least := 1, math.Inf(1)
	around = shapes[0].box
	for i := 1; i < count; i++ {
		around = around.with(shapes[i-1].box)
		cost := costs[i] + float64(around.surface()*float64(i))
		if cost < least {
			best, least = i, cost
		}
	}
	return best
}

// The nearest shape that a ray hits.
func (t *tree) hit(r *ray) (hit, bool) {
	best := hit{math.Inf(1), 0}
	t.look(t.root, r, &best)
	return best, !math.IsInf(best.distance, 1)
}

func (t *tree) look(at int, r *ray, best *hit) {
	n := &t.nodes[at]
	if !n.box.isHit(r, best.distance) {
		return
	}

	if n.isHalves {
		// The nearer half first: often nothing in the other one can be nearer then.
		first, second := n.from, n.to
		if r.to.along(n.axis) <= 0 {
			first, second = second, first
		}
		t.look(first, r, best)
		t.look(second, r, best)
		return
	}

	for i := n.from; i < n.to; i++ {
		distance, ok := t.shapes[i].form.distance(r)
		// Where two shapes meet, the first of them counts.
		if ok && (distance < best.distance || distance == best.distance && i < best.shape) {
			*best = hit{distance, i}
		}
	}
}

type material interface {
	// Where a ray goes on from a place on this, and what is left of its light. `normal` is
	// the direction straight away from the shape, on the side that the ray came from.
	scatter(r *ray, place, normal vec, isOutside bool, random *random) (next ray, colour vec, ok bool)
}

// Sends light in every direction, as paper does.
type matte struct{ colour vec }

func (m *matte) scatter(_ *ray, place, normal vec, _ bool, random *random) (ray, vec, bool) {
	// A little too long is better than a ray along the surface.
	to := normal.times(1.0001).plus(random.direction())
	return newRay(place, to.unit()), m.colour, true
}

// A mirror with a colour, and how rough it is.
type metal struct {
	colour vec
	rough  float64
}

func (m *metal) scatter(r *ray, place, normal vec, _ bool, random *random) (ray, vec, bool) {
	to := r.to.mirrored(normal).plus(random.direction().times(m.rough))
	if to.dot(normal) <= 0 {
		return ray{}, vec{}, false
	}
	return newRay(place, to.unit()), m.colour, true
}

// How much it bends light: 1.5 for window glass.
type glass struct{ bend float64 }

func (g *glass) scatter(r *ray, place, normal vec, isOutside bool, random *random) (ray, vec, bool) {
	ratio := g.bend
	if isOutside {
		ratio = 1 / g.bend
	}
	cos := -r.to.dot(normal)
	left := 1 - float64(float64(ratio*ratio)*(1-float64(cos*cos)))
	var to vec
	if left < 0 || reflected(cos, ratio) > random.float() {
		to = r.to.mirrored(normal)
	} else {
		to = r.to.times(ratio).plus(normal.times(float64(ratio*cos) - math.Sqrt(left)))
	}
	return newRay(place, to.unit()), vec{1, 1, 1}, true
}

// The part of the light that glass sends back: more at a flat angle. This is Schlick's
// formula.
func reflected(cos, ratio float64) float64 {
	least := (1 - ratio) / (1 + ratio)
	start := float64(least * least)
	flat := 1 - cos
	square := float64(flat * flat)
	return start + float64((1-start)*square*square*flat)
}

type light struct{ light vec }

func (*light) scatter(*ray, vec, vec, bool, *random) (ray, vec, bool) { return ray{}, vec{}, false }

type camera struct {
	from vec
	// From there to the middle of the picture, to its right edge and to its upper edge.
	ahead, right, up vec
}

// `wide` is the width of the picture at a distance of 1, which is twice its height.
func newCamera(from, at vec, wide float64) *camera {
	ahead := at.minus(from).unit()
	right := ahead.cross(vec{0, 1, 0}).unit()
	up := right.cross(ahead)
	return &camera{from, ahead, right.times(wide / 2), up.times(wide / 4)}
}

// Through a place in the picture. The middle is 0, and the edges are -1 and 1.
func (c *camera) ray(x, y float64) ray {
	return newRay(c.from, c.ahead.plus(c.right.times(x)).plus(c.up.times(y)).unit())
}

// The light from everywhere else.
type sky struct {
	horizon, top vec
	// Where the sun went down, and its light.
	sun, glow vec
}

func (s *sky) light(to vec) vec {
	// It gets dark quickly on the way up.
	part := math.Sqrt(min(max(float64(to.y*2.5), 0), 1))
	near := max(to.dot(s.sun), 0)
	square := near * near
	fourth := square * square
	strength := fourth * fourth * fourth
	return s.horizon.times(1 - part).plus(s.top.times(part)).plus(s.glow.times(strength))
}

type scene struct {
	tree      *tree
	materials []material
	camera    *camera
	sky       *sky
}

// Reads a text with a thing on each line, and its name and numbers after it.
func readScene(text string) (*scene, error) {
	var shapes []shape
	names := map[string]int{}
	s := &scene{}

	number := 0
	for line := range strings.Lines(text) {
		number++
		words := strings.Fields(line)
		if len(words) == 0 {
			continue
		}

		// `sphere` and `triangle` have the name of a material before the numbers.
		first := 2
		if words[0] == "camera" || words[0] == "sky" {
			first = 1
		}
		var n []float64
		for _, word := range words[min(first, len(words)):] {
			value, err := strconv.ParseFloat(word, 64)
			if err != nil {
				return nil, fmt.Errorf("line %d: `%s` is not a number", number, word)
			}
			n = append(n, value)
		}
		at := func(i int) vec { return vec{n[i], n[i+1], n[i+2]} }

		switch kind, count := words[0], len(n); {
		case kind == "camera" && count == 7:
			s.camera = newCamera(at(0), at(3), n[6])
		case kind == "sky" && count == 12:
			s.sky = &sky{at(0), at(3), at(6).unit(), at(9)}
		case kind == "sphere" || kind == "triangle":
			material, ok := names[words[1]]
			if !ok {
				return nil, fmt.Errorf("line %d: there is no `%s`", number, words[1])
			}
			switch count {
			case 4:
				shapes = append(shapes, shape{&sphere{at(0), n[3]}, material})
			case 9:
				shapes = append(shapes, shape{&triangle{at(0), at(3).minus(at(0)), at(6).minus(at(0))}, material})
			default:
				return nil, fmt.Errorf("line %d: wrong count of numbers", number)
			}
		default:
			var one material
			switch {
			case kind == "matte" && count == 3:
				one = &matte{at(0)}
			case kind == "metal" && count == 4:
				one = &metal{at(0), n[3]}
			case kind == "glass" && count == 1:
				one = &glass{n[0]}
			case kind == "light" && count == 3:
				one = &light{at(0)}
			default:
				return nil, fmt.Errorf("line %d: what is this?", number)
			}
			names[words[1]] = len(s.materials)
			s.materials = append(s.materials, one)
		}
	}

	if s.camera == nil || s.sky == nil {
		return nil, fmt.Errorf("a scene needs a camera and a sky")
	}
	if len(shapes) == 0 {
		return nil, fmt.Errorf("there is nothing in the scene")
	}
	s.tree = newTree(shapes)
	return s, nil
}

type row struct {
	y      int
	pixels []byte
	rays   uint64
}

func (w *row) draw(s *scene, width, samples int) {
	random := &random{uint64(w.y)}
	half := float64(width) / 2

	for x := range width {
		var sum vec
		for range samples {
			across := (float64(x)+random.float())/half - 1
			up := 1 - (float64(w.y)+random.float())/(half/2)
			sum = sum.plus(w.follow(s, s.camera.ray(across, up), random))
		}

		light := sum.times(1 / float64(samples))
		for _, part := range []float64{light.x, light.y, light.z} {
			// The square root is close to how a screen shows light.
			w.pixels = append(w.pixels, byte(float64(min(math.Sqrt(part), 1)*255)+0.5))
		}
	}
}

// The light that comes back along a ray.
func (w *row) follow(s *scene, r ray, random *random) vec {
	left := vec{1, 1, 1}

	for range bounces {
		w.rays++
		hit, ok := s.tree.hit(&r)
		if !ok {
			return left.on(s.sky.light(r.to))
		}

		shape := &s.tree.shapes[hit.shape]
		material := s.materials[shape.material]
		if light, ok := material.(*light); ok {
			return left.on(light.light)
		}

		place := r.at(hit.distance)
		normal := shape.form.normal(place)
		isOutside := r.to.dot(normal) < 0
		if !isOutside {
			normal = normal.times(-1)
		}
		next, colour, ok := material.scatter(&r, place, normal, isOutside, random)
		if !ok {
			break
		}
		r = next
		left = left.on(colour)
	}

	return vec{}
}

// Draws a scene, and writes the picture as a PPM. The picture is half as high as wide.
func run() error {
	width := flag.Int("width", 1200, "the picture is half as high")
	samples := flag.Int("samples", 100, "how many rays start in each pixel")
	oneThread := flag.Bool("one-thread", false, "without this, every processor draws")
	flag.Parse()

	text, err := os.ReadFile(flag.Arg(0))
	if err != nil {
		return err
	}
	scene, err := readScene(string(text))
	if err != nil {
		return err
	}

	threads := runtime.GOMAXPROCS(0)
	if *oneThread {
		threads = 1
	}
	rows := make([]row, *width/2)
	var next atomic.Int64
	var workers sync.WaitGroup
	for range threads {
		workers.Go(func() {
			for {
				y := int(next.Add(1)) - 1
				if y >= len(rows) {
					return
				}
				rows[y].y = y
				rows[y].draw(scene, *width, *samples)
			}
		})
	}
	workers.Wait()

	out := bufio.NewWriter(os.Stdout)
	fmt.Fprintf(out, "P6\n%d %d\n255\n", *width, len(rows))
	rays := uint64(0)
	for _, row := range rows {
		out.Write(row.pixels)
		rays += row.rays
	}
	fmt.Fprintf(os.Stderr, "%d rays\n", rays)
	return out.Flush()
}

func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, "error:", err)
		os.Exit(1)
	}
}
