/**
 * @file Nozomi grammar for tree-sitter
 * @license Apache-2.0 WITH LLVM-exception
 *
 * The rules follow `crates/nozomi_syntax/src/parser/`. Where that parser reads a
 * habit from another language only to explain the mistake, this one gives an error.
 */

/// <reference types="tree-sitter-cli/dsl" />
// @ts-check

const PREC = {
  chain_line: 1,
  range: 1,
  or: 2,
  and: 3,
  compare: 4,
  xor: 5,
  pipe: 6,
  shift: 7,
  add: 8,
  multiply: 9,
  prefix: 10,
  call: 11,
  argument: 12,
};

/** @type {[number, RuleOrLiteral[]][]} */
const OPERATORS = [
  [PREC.or, ['||']],
  [PREC.and, ['&&']],
  [PREC.compare, ['==', '!=', '<', '<=', '>', '>=']],
  [PREC.xor, ['^']],
  [PREC.pipe, ['|>']],
  [PREC.shift, ['<<', '<<%', '>>']],
  [PREC.add, ['+', '-', '+%', '-%']],
  [PREC.multiply, ['*', '/', '%', '*%']],
];

// `src/lexer.rs` has the same list.
const KEYWORDS = [
  'let', 'rec', 'mut', 'and', 'use', 'struct', 'enum', 'trait', 'impl', 'const', 'type', 'val',
  'match', 'with', 'when', 'if', 'then', 'else', 'for', 'while', 'in', 'par', 'fun', 'function',
  'return', 'continue', 'move', 'unsafe', 'async', 'await', 'try', 'true', 'false',
];

// Any byte from 0x80 on can be part of a name.
const WORD = '[0-9A-Za-z_\\u{80}-\\u{10FFFF}]*';
// The type in `5u32`. The compiler says whether there is such a type.
const NUMBER_SUFFIX = `([A-Za-z_]${WORD})?`;
const EXPONENT = '[eE][+-]?[0-9][0-9_]*';

/** @param {RuleOrLiteral} rule */
const list = (rule) => optional(seq(rule, repeat(seq(',', rule)), optional(',')));

/** @param {RuleOrLiteral} separator @param {RuleOrLiteral} rule */
const separated = (separator, rule) => seq(rule, repeat(seq(separator, rule)));

/** @param {GrammarSymbols<any>} $ @param {RuleOrLiteral} line */
const lines = ($, line) => seq($._indent, separated($._newline, line), $._dedent);

/** Without a space in front of it. @param {string} text */
const touching = (text) => alias(token.immediate(text), text);

/** @param {RuleOrLiteral[]} rules */
const one_of = (rules) => (rules.length === 1 ? rules[0] : choice(...rules));

module.exports = grammar({
  name: 'nozomi',

  word: ($) => $.identifier,

  externals: ($) => [
    $._newline,
    $._indent,
    $._dedent,
    $._chain_line,
    $.string_content,
    $.format_spec,
    $._label_colon,
    $._type_arguments_start,
    $._block_comment_rest,
    $._error_sentinel,
  ],

  extras: ($) => [/[ \t\r\n]/, $.line_comment, $.doc_comment, $.block_comment],

  reserved: {
    global: (_) => KEYWORDS,
    member: (_) => [],
  },

  conflicts: ($) => [
    // `let Ok n = try f x else …`, `if c then try f x else …`
    [$.try_expression],
    // `Shape.Box { … }` and `Shape.default`: only the `{` tells.
    [$._primary, $.variant_path],
  ],

  rules: {
    source_file: ($) =>
      seq(
        optional($.shebang),
        optional(seq(optional($._indent), $._statements, optional($._dedent))),
      ),

    shebang: (_) => token(/#![^\n]*/),

    _statements: ($) => separated($._newline, $._statement),

    block: ($) => seq($._indent, $._statements, $._dedent),

    _statement: ($) =>
      choice(
        $.attribute_item,
        $.use_declaration,
        $.mod_declaration,
        $.extern_declaration,
        $.val_declaration,
        $.type_declaration,
        $.struct_declaration,
        $.enum_declaration,
        $.trait_declaration,
        $.impl_declaration,
        $.const_declaration,
        seq($.function_definition, repeat($.and_function), optional($.in_clause)),
        seq($.let_declaration, optional($.in_clause)),
        $.for_statement,
        $.while_statement,
        $.select_statement,
        $.assignment,
        $._expression,
      ),

    // Behind a `then`, an `else` or the `->` of an arm.
    _body: ($) => choice($.block, $.assignment, $._expression),

    _value: ($) => choice($.block, $._expression),

    // Declarations

    attribute_item: ($) => seq('#', '[', list($.attribute), ']'),

    attribute: ($) => seq(field('name', $._name), optional($.attribute_arguments)),

    // Names of lints, or Rust for a Rust derive: `#[arg(long, default_value_t = 1)]`.
    attribute_arguments: ($) => seq('(', repeat($._attribute_token), ')'),

    _attribute_token: ($) =>
      choice(
        token(choice(/"([^"\\]|\\.)*"/, /'([^'\\]|\\.)'/, prec(-1, /[^\s()\[\]"]+/))),
        seq('(', repeat($._attribute_token), ')'),
        seq('[', repeat($._attribute_token), ']'),
      ),

    _member_attributes: ($) => repeat1(seq($.attribute_item, $._newline)),

    use_declaration: ($) => seq('use', field('path', alias($._use_path, $.path))),

    _use_path: ($) =>
      seq(
        $._name,
        repeat(seq(touching('.'), $._member_name)),
        optional(seq(touching('.'), choice($.use_group, token.immediate('*')))),
      ),

    // `use Crate.Shapes.{Square, area}`
    use_group: ($) => seq(token.immediate('{'), $._name, repeat(seq(',', $._name)), optional(','), '}'),

    path: ($) => seq($._name, repeat(seq(touching('.'), $._name))),

    mod_declaration: ($) => prec(1, seq('mod', field('name', $._name))),

    // `extern "sqlite3" as Sqlite`, and what a program uses of that C library.
    extern_declaration: ($) =>
      seq('extern', $.string, 'as', field('name', $._name), optional(field('body', $.block))),

    val_declaration: ($) =>
      seq(
        optional(choice('package', 'default', 'ignorable', 'unsafe')),
        'val',
        field('name', $._member_name),
        optional($.type_parameters),
        ':',
        field('type', $.signature),
      ),

    signature: ($) =>
      separated(
        '->',
        choice(seq($.receiver, optional($.self_fields)), $.labelled_type, $._type_atom),
      ),

    receiver: ($) => seq(optional(seq('&', optional('mut'))), $.self),

    // The fields that a method uses: `&mut self { log, sent }`.
    self_fields: ($) => seq('{', list($.identifier), '}'),

    labelled_type: ($) =>
      seq(
        '~',
        field('label', $.identifier),
        ':',
        field('type', $._type_atom),
        optional(seq('=', field('default', $._expression))),
      ),

    type_declaration: ($) =>
      seq(
        'type',
        field('name', $._name),
        optional($.type_parameters),
        optional(seq(':', $.bounds)),
        optional(seq('=', optional('distinct'), field('type', $._type))),
      ),

    struct_declaration: ($) =>
      seq(
        'struct',
        field('name', $._name),
        optional($.type_parameters),
        optional($.deriving),
        optional(field('body', $.field_block)),
      ),

    deriving: ($) => seq('deriving', separated(',', $.path)),

    field_block: ($) => lines($, seq(optional($._member_attributes), $.field_declaration)),

    field_declaration: ($) => seq(field('name', $.identifier), ':', field('type', $._type)),

    enum_declaration: ($) =>
      seq(
        'enum',
        field('name', $._name),
        optional($.type_parameters),
        optional($.deriving),
        optional(field('body', $.variant_block)),
      ),

    variant_block: ($) => lines($, seq(optional($._member_attributes), $.variant_declaration)),

    variant_declaration: ($) =>
      seq(
        '|',
        field('name', $.type_identifier),
        choice($.record_type, repeat($._type_atom)),
        optional('from'),
      ),

    record_type: ($) => seq('{', list(seq(repeat($.attribute_item), $.field_declaration)), '}'),

    trait_declaration: ($) =>
      seq(
        'trait',
        field('name', $._name),
        optional($.type_parameters),
        optional(seq(':', $.bounds)),
        optional(field('body', $.block)),
      ),

    impl_declaration: ($) =>
      seq(
        'impl',
        optional($.type_parameters),
        optional(seq(field('trait', $._type), 'for')),
        field('type', $._type),
        optional(field('body', $.block)),
      ),

    const_declaration: ($) =>
      seq(
        'const',
        field('name', $._name),
        optional(seq(':', field('type', $._type))),
        '=',
        field('value', $._value),
      ),

    type_parameters: ($) =>
      seq('<', list(choice($.type_parameter, $.const_parameter, $.lifetime)), '>'),

    type_parameter: ($) => seq(field('name', $._name), optional(seq(':', $.bounds))),

    const_parameter: ($) =>
      seq('const', field('name', $._name), optional(seq(':', field('type', $._type_atom)))),

    bounds: ($) => separated('+', $._type_atom),

    // Functions and variables

    function_definition: ($) =>
      seq(
        $._let,
        choice(
          seq('rec', field('name', $.identifier), repeat($._parameter)),
          $._function_name,
        ),
        $._function_rest,
      ),

    _let: (_) => seq(optional('unsafe'), 'let', optional('async')),

    and_function: ($) => seq('and', optional('async'), $._function_name, $._function_rest),

    _function_name: ($) =>
      seq(
        field('name', $.identifier),
        choice(seq($.type_parameters, repeat($._parameter)), repeat1($._parameter)),
      ),

    _function_rest: ($) =>
      seq(optional(seq(':', field('return_type', $._type))), '=', field('body', $._value)),

    _parameter: ($) => choice($.receiver, $.labelled_parameter, $.typed_parameter, $._pattern_atom),

    typed_parameter: ($) =>
      seq('(', field('pattern', $._pattern), ':', field('type', $._type), ')'),

    labelled_parameter: ($) =>
      choice(
        seq('~', field('name', $.identifier)),
        seq('~', '(', $._labelled_parameter_rest),
        seq('(', '~', $._labelled_parameter_rest),
      ),

    _labelled_parameter_rest: ($) =>
      seq(
        field('name', $.identifier),
        optional(seq(':', field('type', $._type))),
        optional(seq('=', field('default', $._expression))),
        ')',
      ),

    let_declaration: ($) =>
      choice(
        seq($._let, field('pattern', $._sure_pattern), $._let_rest),
        prec.right(
          seq(
            $._let,
            field('pattern', $._pattern),
            $._let_rest,
            optional(seq('else', field('alternative', $._value))),
          ),
        ),
      ),

    // It always matches, so an `else` behind it belongs to a `try` in the value.
    _sure_pattern: ($) => prec(1, choice($.identifier, $.wildcard, $.mut_pattern)),

    _let_rest: ($) =>
      seq(optional(seq(':', field('type', $._type))), '=', field('value', $._value)),

    in_clause: ($) => seq('in', optional($._value)),

    // Statements

    for_statement: ($) =>
      seq(
        optional('par'),
        'for',
        field('pattern', choice($._pattern, alias($._mut_parts, $.mut_pattern))),
        'in',
        field('value', $._expression),
        field('body', $.block),
      ),

    while_statement: ($) =>
      seq('while', field('condition', $._expression), field('body', $.block)),

    select_statement: ($) => prec(1, seq('select', field('body', $.select_block))),

    select_block: ($) => lines($, repeat1($.select_arm)),

    select_arm: ($) =>
      seq(
        '|',
        field('pattern', $._pattern),
        '<-',
        field('event', $._expression),
        optional($.when_guard),
        '->',
        field('body', $._body),
      ),

    assignment: ($) =>
      prec.right(
        1,
        seq(
          field('left', $._expression),
          field('operator', choice('=', '+=', '-=', '*=', '/=', '%=')),
          field('right', $._value),
        ),
      ),

    // Expressions

    _expression: ($) => choice($.range_expression, $.binary_expression, $._operand),

    _operand: ($) =>
      choice(
        $._chain,
        $.call_expression,
        $.assert_expression,
        $.unary_expression,
        $.reference_expression,
        $.dyn_expression,
        $.move_expression,
        $.await_expression,
        $.try_expression,
        $.unsafe_expression,
        $.if_expression,
        $.match_expression,
        $.closure,
        $.function_expression,
        $.jump_expression,
      ),

    // A value and the parts that touch it.
    _chain: ($) =>
      choice(
        $._primary,
        $.member_expression,
        alias($._line_member, $.member_expression),
        $.index_expression,
        alias($._touching_call, $.call_expression),
        $.type_application,
      ),

    _primary: ($) =>
      choice(
        $._literal,
        $.identifier,
        alias(choice('select', 'mod', 'package', 'default', 'ignorable'), $.identifier),
        $.type_identifier,
        $.self,
        $.wildcard,
        $.variant,
        $.method_shorthand,
        $.struct_expression,
        $.record_update,
        $.unit,
        $.parenthesized_expression,
        $.tuple_expression,
        $.operator_function,
        $.array_expression,
        $.tagged_string,
        $.typed_hole,
        $.todo,
      ),

    variant: ($) => seq('.', field('name', $.type_identifier)),

    // `.name` is a function that takes a value and gives its `name`, and `.1` one
    // that gives a part of a tuple.
    method_shorthand: ($) => seq('.', field('name', choice(reserved('member', $.identifier), $.integer, $.float))),

    member_expression: ($) =>
      prec(
        PREC.argument,
        seq(
          field('object', $._chain),
          touching('.'),
          field('member', choice($._member_name, $.integer, $.float)),
        ),
      ),

    // `.method` at the start of a line goes on with the whole call above it.
    _line_member: ($) =>
      prec(
        PREC.chain_line,
        seq(
          field('object', choice($._chain, $.call_expression)),
          $._chain_line,
          '.',
          field('member', $._member_name),
        ),
      ),

    index_expression: ($) =>
      prec(
        PREC.argument,
        seq(
          field('object', $._chain),
          touching('['),
          field('index', choice($._expression, $.open_range)),
          ']',
        ),
      ),

    open_range: ($) =>
      choice(seq($._expression, '..'), seq(choice('..', '..='), $._expression)),

    _touching_call: ($) =>
      prec(PREC.argument, seq(field('function', $._chain), $.arguments)),

    arguments: ($) => seq(touching('('), list($._expression), ')'),

    type_application: ($) =>
      prec(
        PREC.argument,
        seq($._chain, alias($._type_arguments_of_value, $.type_arguments)),
      ),

    _type_arguments_of_value: ($) => seq(alias($._type_arguments_start, '<'), $._type_arguments_rest),

    call_expression: ($) =>
      prec.right(PREC.call, seq(field('function', $._chain), repeat1($._argument))),

    _argument: ($) =>
      prec(
        PREC.argument,
        choice(
          $._chain,
          $.reference_expression,
          $.labelled_argument,
          alias($._move_argument, $.move_expression),
          alias($._unsafe_argument, $.unsafe_expression),
          $.closure,
          $.function_expression,
        ),
      ),

    _move_argument: ($) => prec(PREC.argument, seq('move', $._argument)),

    _unsafe_argument: ($) => prec(PREC.argument, seq('unsafe', $._argument)),

    labelled_argument: ($) =>
      prec.right(
        PREC.argument,
        seq('~', field('label', $.identifier), optional(seq(alias($._label_colon, ':'), $._argument))),
      ),

    assert_expression: ($) => prec.right(seq('assert', $._expression)),

    range_expression: ($) =>
      prec.left(PREC.range, seq($._expression, field('operator', choice('..', '..=')), $._expression)),

    binary_expression: ($) =>
      choice(
        ...OPERATORS.map(([precedence, operators]) =>
          prec.left(
            precedence,
            seq(
              field('left', $._expression),
              field('operator', one_of(operators)),
              field('right', $._expression),
            ),
          ),
        ),
      ),

    operator_function: ($) =>
      seq('(', field('operator', choice(...OPERATORS.flatMap(([, operators]) => operators))), ')'),

    unary_expression: ($) =>
      prec(PREC.prefix, seq(field('operator', choice('-', '!', '*')), $._operand)),

    reference_expression: ($) =>
      prec(
        PREC.argument,
        seq('&', optional('mut'), choice($._chain, alias($._dereference, $.unary_expression))),
      ),

    _dereference: ($) =>
      prec(PREC.argument, seq(field('operator', '*'), choice($._chain, alias($._dereference, $.unary_expression)))),

    dyn_expression: ($) => prec(PREC.prefix, seq('dyn', $.reference_expression)),

    move_expression: ($) => prec(PREC.prefix, seq('move', $._operand)),

    await_expression: ($) => prec(PREC.prefix, seq('await', $._operand)),

    try_expression: ($) =>
      prec(PREC.prefix, seq('try', $._operand, optional(prec.dynamic(-1, $.try_else)))),

    try_else: ($) => seq('else', choice($.string, $.variant, alias($._try_variant, $.call_expression))),

    _try_variant: ($) =>
      prec(PREC.call, seq(field('function', $.variant), $._argument)),

    unsafe_expression: ($) => prec(PREC.prefix, seq('unsafe', choice($.block, $._operand))),

    if_expression: ($) =>
      prec.right(
        seq(
          'if',
          field('condition', choice($._expression, $.let_condition)),
          'then',
          field('consequence', $._body),
          optional(seq('else', field('alternative', $._body))),
        ),
      ),

    let_condition: ($) =>
      seq('let', field('pattern', $._pattern), '=', field('value', $._expression)),

    match_expression: ($) =>
      prec.right(
        seq('match', field('value', $._expression), 'with', field('body', $._arms)),
      ),

    function_expression: ($) => prec.right(seq('function', field('body', $._arms))),

    _arms: ($) => choice($.match_block, alias($.inline_arms, $.match_block)),

    match_block: ($) => lines($, repeat1($.match_arm)),

    inline_arms: ($) => prec.right(repeat1($.match_arm)),

    match_arm: ($) =>
      prec.right(
        seq(
          '|',
          field('pattern', $._pattern),
          optional($.when_guard),
          '->',
          field('body', $._body),
        ),
      ),

    when_guard: ($) => seq('when', $._expression),

    closure: ($) =>
      prec.right(
        seq('fun', repeat(choice($.typed_parameter, $._pattern_atom)), '->', field('body', $._value)),
      ),

    jump_expression: ($) =>
      prec.right(
        seq(
          choice('return', 'fail', 'break', 'continue'),
          optional($._expression),
          optional($.if_guard),
        ),
      ),

    if_guard: ($) => prec.right(seq('if', $._expression)),

    struct_expression: ($) =>
      prec(
        PREC.argument,
        seq(
          field('name', choice($.type_identifier, $.variant, $.variant_path)),
          '{',
          list($.field_value),
          '}',
        ),
      ),

    field_value: ($) =>
      seq(field('name', $.identifier), optional(seq(':', field('value', $._expression)))),

    record_update: ($) =>
      seq('{', field('value', $._expression), 'with', list($._updated_field), '}'),

    _updated_field: ($) => alias($._full_field_value, $.field_value),

    _full_field_value: ($) =>
      seq(field('name', $.identifier), ':', field('value', $._expression)),

    unit: (_) => seq('(', ')'),

    parenthesized_expression: ($) => seq('(', $._expression, ')'),

    tuple_expression: ($) =>
      seq('(', $._expression, ',', list($._expression), ')'),

    array_expression: ($) => seq('[', list($._expression), ']'),

    typed_hole: (_) => '???',

    todo: (_) => '...',

    // Patterns

    _pattern: ($) => choice($._pattern_alternative, $.or_pattern, $.as_pattern),

    or_pattern: ($) =>
      prec.left(seq($._pattern_alternative, repeat1(seq('|', $._pattern_alternative)))),

    as_pattern: ($) =>
      seq(choice($._pattern_alternative, $.or_pattern), 'as', field('name', $.identifier)),

    _pattern_alternative: ($) => choice($._pattern_atom, $.variant_pattern),

    variant_pattern: ($) =>
      prec(
        1,
        seq(
          field('name', $._variant_name),
          choice($.record_pattern, repeat1($._pattern_atom)),
        ),
      ),

    _variant_name: ($) => choice($.type_identifier, $.variant, $.variant_path),

    variant_path: ($) =>
      seq(choice($.type_identifier, $.identifier), repeat1(seq(touching('.'), $._name))),

    _pattern_atom: ($) =>
      choice(
        $.identifier,
        $.wildcard,
        $._variant_name,
        $.range_pattern,
        $.mut_pattern,
        $.reference_pattern,
        $._literal,
        $.negative_number,
        $.unit,
        $.tuple_pattern,
        $.list_pattern,
        $.record_pattern,
      ),

    // `'a'..='z'`
    range_pattern: ($) => {
      const end = choice($._literal, $.negative_number);
      return seq(end, choice('..', '..='), end);
    },

    mut_pattern: ($) => seq('mut', $.identifier),

    // `for mut (x, n) in pairs` changes the parts of each item.
    _mut_parts: ($) => seq('mut', choice($.tuple_pattern, $.variant_pattern, $.record_pattern)),

    // In `&mut x` the `mut` belongs to `x` as well as it does to the `&`.
    reference_pattern: ($) => seq('&', $._pattern_atom),

    negative_number: ($) => seq('-', choice($.integer, $.float)),

    tuple_pattern: ($) => seq('(', separated(',', $._pattern), optional(','), ')'),

    list_pattern: ($) => seq('[', list(choice($._pattern, $.rest_pattern)), ']'),

    // `..rest`
    rest_pattern: ($) => seq('..', optional($.identifier)),

    record_pattern: ($) => seq('{', list(choice($.field_pattern, alias('..', $.rest_pattern))), '}'),

    field_pattern: ($) =>
      choice(
        seq(optional('mut'), field('name', $.identifier)),
        seq(field('name', $.identifier), ':', field('pattern', $._pattern)),
      ),

    // Types

    _type: ($) => choice($.function_type, $._type_atom),

    function_type: ($) => seq($._type_atom, repeat1(seq('->', $._type_atom))),

    _type_atom: ($) => choice($._whole_type, $.optional_type, $.async_type),

    async_type: ($) => seq('async', $._type_atom),

    // `&T?` is an optional borrow, so the `?` is for all that is before it.
    optional_type: ($) => seq(choice($._whole_type, $.optional_type), touching('?')),

    _whole_type: ($) =>
      choice(
        $._type_name,
        $.generic_type,
        $.reference_type,
        $.pointer_type,
        $.dyn_type,
        $.tuple_type,
        $.array_type,
        $.wildcard_type,
      ),

    _type_name: ($) =>
      choice(alias($.identifier, $.type_identifier), $.type_identifier, $.type_path),

    type_path: ($) => seq($._name, repeat1(seq(touching('.'), $._member_name))),

    generic_type: ($) => seq(field('name', $._type_name), $.type_arguments),

    type_arguments: ($) => seq(touching('<'), $._type_arguments_rest),

    _type_arguments_rest: ($) =>
      seq(list(choice($._type, $.associated_type, $.lifetime, $.integer)), '>'),

    associated_type: ($) => seq(field('name', $.type_identifier), '=', $._type),

    reference_type: ($) => seq('&', optional($.lifetime), optional('mut'), $._whole_type),

    pointer_type: ($) => seq('*', choice('mut', 'const'), $._whole_type),

    dyn_type: ($) => seq('dyn', $._type_name),

    tuple_type: ($) => seq('(', list($._type), ')'),

    array_type: ($) => seq('[', $._type, optional(seq(';', field('length', $._expression))), ']'),

    wildcard_type: (_) => '_',

    // Names and literals

    _name: ($) => choice($.identifier, $.type_identifier),

    // After a `.` and after `val`, a keyword is a name too.
    _member_name: ($) => reserved('member', choice($.identifier, $.type_identifier)),

    identifier: (_) => new RustRegex('[a-z_[^\\x00-\\x7F]--\\p{Uppercase}]' + WORD),

    type_identifier: (_) => new RustRegex('\\p{Uppercase}' + WORD),

    self: (_) => 'self',

    wildcard: (_) => '_',

    lifetime: (_) => new RustRegex("'[A-Za-z_\\u{80}-\\u{10FFFF}]" + WORD),

    _literal: ($) =>
      choice(
        $.integer,
        $.float,
        $.boolean,
        $.character,
        $.string,
        $.byte_string,
        $.raw_string,
      ),

    boolean: (_) => choice('true', 'false'),

    integer: (_) => new RustRegex('[0-9][0-9_]*' + NUMBER_SUFFIX),

    float: (_) =>
      token(
        prec(
          1,
          new RustRegex(
            `[0-9][0-9_]*(\\.[0-9][0-9_]*(${EXPONENT})?|${EXPONENT})${NUMBER_SUFFIX}`,
          ),
        ),
      ),

    character: (_) => token(seq("'", choice(/[^\\']/, /\\u\{[0-9A-Fa-f]+\}/, /\\[^\n]/), "'")),

    string: ($) => seq('"', $._string_rest),

    byte_string: ($) => seq('b"', $._string_rest),

    // `sql"…"`: the name touches the text.
    tagged_string: ($) =>
      prec(PREC.argument, seq(field('tag', $.identifier), alias($._touching_string, $.string))),

    _touching_string: ($) => seq(touching('"'), $._string_rest),

    _string_rest: ($) =>
      seq(
        repeat(choice($.string_content, $.escape_sequence, $.interpolation)),
        touching('"'),
      ),

    raw_string: (_) => /r"[^"]*"/,

    escape_sequence: (_) => token.immediate(/\\(u\{[0-9A-Fa-f]*\}|[^u]|u)/),

    interpolation: ($) => seq(touching('#{'), $._expression, optional($.format_spec), '}'),

    // Comments

    line_comment: (_) => token(/\/\/[^\n]*/),

    doc_comment: (_) => token(prec(1, /\/\/[\/!][^\n]*/)),

    block_comment: ($) => seq('/*', $._block_comment_rest),
  },
});
