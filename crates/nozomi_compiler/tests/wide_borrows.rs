//! In a built program a borrow of a text or a list is a place and a length, so
//! that a part of one is a borrow too. A pointer to a whole String can't be.

use nozomi_compiler::build::to_rust;

const PROGRAM: &str = r##"
struct Request
  method: &String
  path: &String

struct Table
  rows: &Vector<Vector<u32>>

let longest (a: &String) (b: &String) : &String = if a.len > b.len then a else b
let first (table: &Table) : &Vector<u32> = &table.rows[0]
let sizes (words: &Vector<&String>) = words |> .map .len
let age (ages: &Map<&String, u32>) (name: &String) = ages.get name

let main () =
  let (method, path) = ("GET", "/orders")
  let request = Request { method: &method, path: &path }
  let rows: Vector<Vector<u32>> = [[1, 2], [3]]
  let table = Table { rows: &rows }
  let mut ages: Map<&String, u32> = Map.new
  ages[request.path] = 4
  print (longest request.method request.path)
  print "#{first (&table):?} #{sizes (&[request.path]):?} #{age (&ages) (&path):?}"
"##;

#[test]
fn a_borrow_of_a_text_or_a_list_is_a_place_and_a_length() {
    let rust = to_rust("main.nz", PROGRAM).unwrap_or_else(|_| panic!("the program has an error")).source;
    let program = rust.split("\nmod nz").next().unwrap();

    for wide in ["f_method: nz::Str<'a>", "f_rows: nz::List<'a, Vector<u32>>", "nz::List<'_, nz::Str<'_>>"] {
        assert!(program.contains(wide), "no `{wide}` in:\n{program}");
    }

    for name in ["longest", "first", "sizes", "age"] {
        let start = program.find(&format!("\nfn {name}_")).unwrap() + 1;
        let head = program[start..].lines().next().unwrap();
        assert!(head.contains("nz::Str<") || head.contains("nz::List<"), "{head}");
    }

    // `&'a String` and `&'_ Vector<u32>`, but not a `&'_ mut String`.
    let is_thin = |after: &&str| {
        let of = after.split_once(' ').filter(|_| after.starts_with('\'')).map_or("", |(_, of)| of);
        of.starts_with("String") || of.starts_with("Vector<") || of.starts_with("nz::Borrows<")
    };
    let thin: Vec<&str> = program.split('&').skip(1).filter(is_thin).collect();
    assert!(thin.is_empty(), "{thin:#?}");
}
