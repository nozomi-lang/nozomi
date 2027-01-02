The code wants to own a value that it has only borrowed. Taking it would leave a
hole in the thing it is a part of.

```nozomi
let main () =
  let names = ["ann", "bob"]
  let mut kept: Vector<String> = []
  kept.push names[0]
  print "#{kept.len} #{names.len}"
```

Write this instead:

```nozomi
let main () =
  let names = ["ann", "bob"]
  let mut kept: Vector<String> = []
  kept.push names[0].clone
  print "#{kept.len} #{names.len}"
```

A part of a text is a borrow of that text too. `line.trim`, `text.lines` and the other
methods that give parts copy nothing, so a part needs a `.clone` where a `String` of its
own is wanted:

```nozomi
struct User
  name: String

let read (line: &String) = User { name: line.trim.clone }

let shorten (name: &String) =
  if name.len < 10 then name.trim.clone else "#{name.get (0..9) |> .unwrap_or ""}…"

let main () =
  let mut text = " ann "
  text = text.trim.clone
  let texts: Vector<String> = "a b".words |> .map .clone
  print "#{(read text).name} #{shorten text} #{texts.len}"
```

The methods of a list lend its items as well: `tasks.sorted` is a `Vector<&Task>`. Copy
them with `.map .clone` to keep them, or give them away with `move` if nothing uses the list
after that:

```nozomi
struct Task
  name: String
  hours: u32

struct Plan
  tasks: Vector<Task>

let main () =
  let tasks = [Task { name: "sew", hours: 3 }, Task { name: "cook", hours: 1 }]
  let two = Plan { tasks: tasks.take 2 |> .map .clone }
  let long = Plan { tasks: (move tasks).filter (fun t -> t.hours > 2) }
  print "#{two.tasks.len} #{long.tasks[0].name}"
```

A Map and a Set do the same: `ages.keys` is a `Vector<&String>`, and `(move ages).keys`
gives the keys themselves. `these.union those` is a `Set<&String>`. Write
`(move these).union (move those)` if nothing uses the two after that, and
`these.union those |> .map .clone |> .to_set` otherwise.

Where a borrow is enough, `&names[0]` copies nothing. To take the items instead of
copying them, loop with `for name in move names`.

A `match` borrows its value as well. If several parts of it are needed, take the whole value with
one `move`, and no part needs a copy:

```nozomi
struct Task
  name: String
  tags: Vector<String>

enum Command
  | Add { name: String, tags: Vector<String> }
  | Clear

let task_of (command: Command) : Task? =
  match move command with
    | .Add { name, tags } -> Some (Task { name, tags })
    | .Clear -> None

let main () =
  let task = task_of .Add { name: "sew", tags: ["home"] }
  if let Some task = task then print "#{task.name} #{task.tags:?}"
```

The `..rest` of a list pattern is a borrowed part too, so `match move xs` can't name it. Leave
out the `move`, or cut the Vector in two:

```nozomi
let main () =
  let mut names = ["ann", "bob", "cy"]
  if let [first, ..rest] = names then print "#{first} and #{rest.len} more"
  let others = names.split_off 1
  print "#{names:?} #{others:?}"
```

A function that borrows a value with `&mut` can take a part out and leave another in
its place. `replace` gives the old value, and `.take` does the same for an Option and
leaves `None`:

```nozomi
struct Queue
  waiting: Vector<String>
  next: String?

let take_all (q: &mut Queue) : Vector<String> =
  replace &mut q.waiting []

let main () =
  let mut q = Queue { waiting: ["ann", "bob"], next: Some "cy" }
  let first = q.next.take
  let all = take_all &mut q
  print "#{first:?} #{all:?} #{q.waiting.len}"
```

A value whose type has an `impl Drop` is needed whole when it ends, so none of its fields
can be moved out, not even by a pattern. Copy the field, borrow it, or leave something else
in its place:

```nozomi
struct Job
  name: String

impl Drop for Job
  let drop &mut self = print "the end of #{self.name}"

let main () =
  let mut job = Job { name: "sew" }
  let copy = job.name.clone
  let name = replace &mut job.name "nothing"
  print "#{copy} #{name}"
```

`drop` ends a value, so it needs the value too. A parameter that is borrowed has its owner in
the caller, and `drop` would do nothing to it. Say that the function takes the value, in the
type of the parameter and in the `val` line if there is one:

```nozomi
struct Job
  name: String

impl Drop for Job
  let drop &mut self = print "the end of #{self.name}"

let finish (job: Job) =
  print "#{job.name} is done"
  drop job

let main () =
  finish Job { name: "sew" }
  print "after"
```

In a loop, `for job in move jobs` takes each of them. In other places, leave out the `drop`: the
value ends with what owns it.
