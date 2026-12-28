; When two patterns match, the later one wins.
;
; `editors/zed/languages/nozomi/highlights.scm` is a copy of this file, and a
; test in `crates/nozomi_syntax/tests/editors.rs` says so when they differ.

; Names

(identifier) @variable

(wildcard) @variable

(self) @variable.builtin

(type_identifier) @type

((type_identifier) @type.builtin
  (#any-of? @type.builtin
    "bool" "char" "f32" "f64" "i8" "i16" "i32" "i64" "i128" "isize" "u8" "u16" "u32" "u64" "u128"
    "usize"))

((type_identifier) @constant
  (#match? @constant "^[A-Z][A-Z0-9_]+$"))

(path
  (identifier) @module)

(type_path
  (identifier) @module)

(lifetime) @label

; Fields

(member_expression
  member: (identifier) @property)

(method_shorthand
  name: (identifier) @property)

(field_declaration
  name: (identifier) @property)

(field_value
  name: (identifier) @property)

(field_pattern
  name: (identifier) @property)

(self_fields
  (identifier) @property)

; Parameters

(function_definition
  (identifier) @variable.parameter)

(and_function
  (identifier) @variable.parameter)

(closure
  (identifier) @variable.parameter)

(typed_parameter
  pattern: (identifier) @variable.parameter)

(typed_parameter
  pattern: (mut_pattern
    (identifier) @variable.parameter))

(labelled_parameter
  name: (identifier) @variable.parameter)

(labelled_type
  label: (identifier) @variable.parameter)

(labelled_argument
  label: (identifier) @variable.parameter)

(closure
  body: (identifier) @variable)

; Functions

(function_definition
  name: (identifier) @function)

(function_definition
  body: (identifier) @variable)

(and_function
  name: (identifier) @function)

(and_function
  body: (identifier) @variable)

(val_declaration
  name: (identifier) @function)

(call_expression
  function: (identifier) @function.call)

(call_expression
  function: (member_expression
    member: (identifier) @function.method.call))

(call_expression
  function: (method_shorthand
    name: (identifier) @function.method.call))

(call_expression
  function: (type_application
    (identifier) @function.call))

(call_expression
  function: (type_application
    (member_expression
      member: (identifier) @function.method.call)))

((call_expression
  function: (identifier) @function.builtin)
  (#eq? @function.builtin "print"))

(tagged_string
  tag: (identifier) @function.macro)

; Variants

(variant
  name: (type_identifier) @constructor)

(variant_declaration
  name: (type_identifier) @constructor)

(variant_pattern
  name: (type_identifier) @constructor)

(call_expression
  function: (type_identifier) @constructor)

((type_identifier) @constructor
  (#any-of? @constructor "Some" "None" "Ok" "Err"))

; Literals

(integer) @number

(float) @number.float

(boolean) @boolean

[
  (string)
  (byte_string)
  (raw_string)
  (character)
] @string

(escape_sequence) @string.escape

(format_spec) @string.special

(member_expression
  member: [
    (integer)
    (float)
  ] @property)

[
  (typed_hole)
  (todo)
] @constant.builtin

; Comments

[
  (line_comment)
  (block_comment)
] @comment

(doc_comment) @comment.documentation

(shebang) @keyword.directive

; Keywords

[
  "let"
  "rec"
  "and"
  "with"
  "val"
  "in"
  "as"
  "assert"
  "deriving"
  "from"
  "distinct"
] @keyword

[
  "fun"
  "function"
] @keyword.function

[
  "struct"
  "enum"
  "trait"
  "impl"
  "type"
] @keyword.type

[
  "mut"
  "const"
  "move"
  "unsafe"
  "dyn"
  "package"
  "default"
  "ignorable"
  "extern"
] @keyword.modifier

[
  "use"
  "mod"
  "import"
] @keyword.import

[
  "if"
  "then"
  "else"
  "match"
  "when"
] @keyword.conditional

[
  "for"
  "while"
  "par"
  "break"
  "continue"
] @keyword.repeat

[
  "async"
  "await"
  "select"
] @keyword.coroutine

[
  "try"
  "fail"
] @keyword.exception

"return" @keyword.return

(attribute_item) @attribute

; Operators and punctuation

[
  "="
  "+="
  "-="
  "*="
  "/="
  "%="
  "||"
  "&&"
  "=="
  "!="
  "<="
  ">="
  "^"
  "|>"
  "<<"
  "<<%"
  ">>"
  "+"
  "-"
  "+%"
  "-%"
  "*"
  "/"
  "%"
  "*%"
  "!"
  "&"
  "|"
  "->"
  "<-"
  ".."
  "..="
  "@"
  "~"
  "?"
] @operator

(binary_expression
  operator: [
    "<"
    ">"
  ] @operator)

(operator_function
  operator: [
    "<"
    ">"
  ] @operator)

[
  ","
  ":"
  ";"
  "."
] @punctuation.delimiter

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

(type_arguments
  [
    "<"
    ">"
  ] @punctuation.bracket)

(type_parameters
  [
    "<"
    ">"
  ] @punctuation.bracket)

(interpolation
  [
    "#{"
    "}"
  ] @punctuation.special)
