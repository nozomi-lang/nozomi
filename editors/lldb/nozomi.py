"""Shows the values of a Nozomi program in lldb as the program itself prints them with `:?`.

    (lldb) command script import /path/to/nozomi/editors/lldb/nozomi.py

Only a program from `nozomi build --debug` has values.
"""

import re
import struct
from decimal import Decimal

import lldb

# Longer ones end with `…`.
MOST_ITEMS = 100
MOST_BYTES = 1000
DEEPEST = 6

# lldb knows no `\w`.
OWN = r"^nozomi_[a-z0-9_]+::([a-zA-Z0-9_]+::)*[A-Z][a-zA-Z0-9_]*(<.*>)?$"
OF_RUST = [r"^core::option::Option<.*>$", r"^core::result::Result<.*>$", r"^\(.+,.*\)$", r"^alloc::boxed::Box<.*>$"]
WHOLE = {lldb.eBasicTypeUnsignedChar, lldb.eBasicTypeUnsignedShort, lldb.eBasicTypeUnsignedInt,
         lldb.eBasicTypeUnsignedLong, lldb.eBasicTypeUnsignedLongLong}
SIGNED = {lldb.eBasicTypeSignedChar, lldb.eBasicTypeChar, lldb.eBasicTypeShort, lldb.eBasicTypeInt,
          lldb.eBasicTypeLong, lldb.eBasicTypeLongLong}
FLOATS = {lldb.eBasicTypeFloat: "<f", lldb.eBasicTypeDouble: "<d"}
ESCAPES = {"\\": "\\\\", "\n": "\\n", "\r": "\\r", "\t": "\\t", "\0": "\\0"}


class NotThere(Exception):
    """The memory can't be read: most often the variable has no value yet. What is there by chance can
    also be no character."""


def raw(value):
    """The value as Rust has it, and not behind a borrow."""
    value = value.GetNonSyntheticValue()

    while value.GetType().IsPointerType() or value.GetType().IsReferenceType():
        if value.GetValueAsUnsigned() == 0:
            raise NotThere

        value = value.Dereference().GetNonSyntheticValue()

    return value


def field(value, *names):
    for name in names:
        value = value.GetChildMemberWithName(name).GetNonSyntheticValue()

        if not value.IsValid():
            raise NotThere

    return value


def has(value, name):
    return value.GetChildMemberWithName(name).IsValid()


def start_of(block):
    """The address that a `Block` has, and the type of its items."""
    start = field(block, "f_start")

    while not start.GetType().IsPointerType():
        start = start.GetChildAtIndex(0).GetNonSyntheticValue()

        if not start.IsValid():
            raise NotThere

    return start.GetValueAsUnsigned(), start.GetType().GetPointeeType()


def slice_of(value):
    """Where the items of a list or the bytes of a text start, their type, and how many there are."""
    if has(value, "f_utf8"):
        value = field(value, "f_utf8")

    if has(value, "f_block") and has(value, "f_count"):
        return *start_of(field(value, "f_block")), field(value, "f_count").GetValueAsUnsigned()

    while not has(value, "data_ptr"):
        value = field(value, "__0")

    start = field(value, "data_ptr")
    return start.GetValueAsUnsigned(), start.GetType().GetPointeeType(), field(value, "length").GetValueAsUnsigned()


def item_at(value, name, start, type, i):
    return value.CreateValueFromAddress(name, start + i * type.GetByteSize(), type)


def word_at(value, address):
    error = lldb.SBError()
    word = value.GetProcess().ReadUnsignedFromMemory(address, 8, error)

    if error.Fail():
        raise NotThere

    return word


def entries_of(value):
    """The places of the entries of a Map, without the gaps of those that are gone."""
    entries = field(value, "f_entries")
    start, type = start_of(field(entries, "f_block"))
    places = range(min(field(entries, "f_end").GetValueAsUnsigned(), MOST_ITEMS * 10))
    words = field(entries, "f_table", "f_words")

    if field(words, "f_size").GetValueAsUnsigned() > 0:
        # See `std/core/table.nz`: the number of gaps, and then a bit for each entry.
        gaps = start_of(words)[0] + (field(entries, "f_table", "f_last_group").GetValueAsUnsigned() + 1) * 5 * 8

        if word_at(value, gaps) > 0:
            places = [i for i in places if word_at(value, gaps + 8 + i // 64 * 8) >> i % 64 & 1 == 0]

    return [item_at(value, "[%d]" % n, start, type, i) for n, i in enumerate(places[:MOST_ITEMS])]


def keys_of(value):
    """The items of a Set, which is a Map with only keys."""
    return [field(raw(entry), "f_key") for entry in entries_of(field(value, "f_items"))]


def variant_of(value):
    """The name of the variant that an enum has now, and what is in it."""
    variants = field(value, "$variants$")
    found = None

    for variant in variants:
        variant = variant.GetNonSyntheticValue()

        if not has(variant, "$discr$"):
            found = found or variant
        elif variant.GetName() == "$variant$%d" % field(variant, "$discr$").GetValueAsUnsigned():
            found = variant
            break

    if found is None:
        raise NotThere

    inside = field(found, "value")
    name = re.sub(r"<.*|:\d+$", "", found.GetType().GetName().rsplit("$Inner::", 1)[1].replace("$Variant", ""))
    name = name.removeprefix("V_")

    # A large one is behind a pointer.
    if inside.GetNumChildren() == 1 and inside.GetChildAtIndex(0).GetType().IsPointerType():
        boxed = inside.GetChildAtIndex(0).GetType().GetPointeeType().GetName()

        if re.search(r"_%s(<.*>)?$" % name, boxed):
            inside = raw(inside.GetChildAtIndex(0))

    return name, inside


def parts(value):
    """The names and values in a struct or a tuple."""
    all = [(name_at(value, i), value.GetChildAtIndex(i).GetNonSyntheticValue()) for i in range(value.GetNumChildren())]
    shown = (one for one in all if "PhantomData" not in one[1].GetType().GetName())
    named = [(re.sub(r"^(f_|p?__|p(?=\d))", "", name), child) for name, child in shown]
    # Rust can have them in another order.
    return sorted(named, key=lambda one: int(one[0]) if one[0].isdigit() else 0)


def name_at(value, i):
    # A `()` has no name itself.
    return value.GetChildAtIndex(i).GetName() or value.GetType().GetFieldAtIndex(i).GetName() or ""


def name_of(type):
    """`nozomi_types::of_Item_1::Item_1` is an `Item`."""
    name = type.GetName().split("<")[0].rsplit("::", 1)[-1]
    return re.sub(r"_\d+$", "", name).rsplit("_", 1)[-1]


def is_record(value):
    return value.GetNumChildren() > 0 and name_at(value, 0).startswith("f_")


def escaped(text, quote):
    shown = (c if c.isprintable() else "\\u{%x}" % ord(c) for c in text)
    return quote + "".join("\\" + c if c == quote else ESCAPES.get(t, c) for t, c in zip(text, shown)) + quote


def show_text(value):
    start, _, count = slice_of(value)

    if count == 0:
        return '""'

    error = lldb.SBError()
    bytes = value.GetProcess().ReadMemory(start, min(count, MOST_BYTES), error)

    if error.Fail():
        raise NotThere

    return escaped(bytes.decode("utf-8", "ignore"), '"') + ("…" if count > MOST_BYTES else "")


def show_float(value, kind):
    memory = bytes(value.GetData().uint8s)
    number = struct.unpack(kind, memory)[0]

    if number != number:
        return "NaN"
    if number in (float("inf"), float("-inf")):
        return str(number)

    def is_same(text):
        try:
            return struct.pack(kind, float(text)) == memory
        except OverflowError:
            return False

    # The shortest text for the same number.
    text = next(filter(is_same, ("%.*g" % (digits, number) for digits in range(1, 18))))
    text = format(Decimal(text), "f")
    return text + (".0" if "." not in text and abs(number) < 1e15 else "")


def show_list(items, count, depth, brackets="[]"):
    shown = [show(item, depth + 1) for item in items]

    if count > len(shown):
        shown.append("…")

    return brackets[0] + ", ".join(shown) + brackets[1]


def show_inside(value, depth):
    """What is in a variant: ` 1.5 2.5` or ` { x: 1 }`."""
    if is_record(value):
        return " { %s }" % ", ".join("%s: %s" % (name, show(part, depth + 1)) for name, part in parts(value))

    shown = ((show(part, depth + 1), needs_parentheses(raw(part))) for _, part in parts(value))
    return "".join(" (%s)" % text if is_compound else " " + text for text, is_compound in shown)


def needs_parentheses(value):
    """Is this a negative number, or a variant with something in it? `Some (Some 1)`"""
    if has(value, "$variants$"):
        inside = variant_of(value)[1]
        return inside.GetNumChildren() > 0 and not is_record(inside)

    return show(value).startswith("-")


def show(value, depth=0):
    value = raw(value)

    # lldb reads nothing for a `()`.
    if not value.IsValid() or value.GetType().GetName() in ("()", "void"):
        return "()"

    type = value.GetType().GetCanonicalType()
    basic, name = type.GetBasicType(), type.GetName()

    if basic == lldb.eBasicTypeBool:
        return "true" if value.GetValueAsUnsigned() else "false"
    if basic == lldb.eBasicTypeChar32:
        return escaped(chr(value.GetValueAsUnsigned()), "'")
    if basic in WHOLE:
        return str(value.GetValueAsUnsigned())
    if basic in SIGNED:
        return str(value.GetValueAsSigned())
    if basic in FLOATS:
        return show_float(value, FLOATS[basic])
    if depth > DEEPEST:
        return "…"
    if has(value, "$variants$"):
        variant, inside = variant_of(value)
        return variant + show_inside(inside, depth)
    if has(value, "f_utf8") or name.endswith("::Str") or name == "&str":
        return show_text(value)
    if has(value, "f_entries"):
        entries = [[show(part, depth + 1) for _, part in parts(entry)] for entry in entries_of(value)]
        return "{%s}" % ", ".join(": ".join(entry) for entry in entries)
    if is_list(value):
        start, of, count = slice_of(value)
        return show_list([item_at(value, "item", start, of, i) for i in range(min(count, MOST_ITEMS))], count, depth)
    if type.IsArrayType():
        return show_list(list(value)[:MOST_ITEMS], value.GetNumChildren(), depth)
    if type.GetTypeClass() == lldb.eTypeClassEnumeration:
        return value.GetValue().rsplit("::", 1)[-1].removeprefix("V_")
    if name.startswith("("):
        return "(%s)" % ", ".join(show(part, depth + 1) for _, part in parts(value))
    if is_set(value):
        keys = keys_of(value)
        return show_list(keys, len(keys), depth, "{}")
    if name_of(type) == "Range" and has(value, "start"):
        return "%s..%s" % (show(field(value, "start")), show(field(value, "end")))
    if re.match(OWN, name):
        inside = ", ".join("%s: %s" % (part, show(of, depth + 1)) for part, of in parts(value))
        return "%s { %s }" % (name_of(type), inside) if inside else name_of(type)

    return value.GetValue() or value.GetSummary() or "…"


def is_list(value):
    name = value.GetType().GetName()
    return has(value, "f_block") and has(value, "f_count") or re.search(r"(::List<.*>|^&(mut )?\[.*\])$", name) is not None


def is_set(value):
    return name_of(value.GetType()) == "Set" and has(value, "f_items")


def summary(value, _):
    # Where a line makes a text of several values.
    if value.GetName() == "nz_text":
        return "(made by Nozomi)"

    try:
        return show(value)
    except (NotThere, ValueError):
        return "<no value yet>"


class Children:
    """What an editor shows below a value: the items of a list, the fields of a struct."""

    def __init__(self, value, _):
        self.value = value
        self.all = []

    def update(self):
        try:
            self.all = self.find(raw(self.value))
        except (NotThere, ValueError):
            self.all = []

    def find(self, value):
        if has(value, "f_utf8") or value.GetType().GetName().endswith("::Str"):
            return []
        if has(value, "$variants$"):
            value = variant_of(value)[1]
        if is_set(value):
            return [key.Clone("[%d]" % i) for i, key in enumerate(keys_of(value))]
        if has(value, "f_entries"):
            return entries_of(value)
        if is_list(value):
            start, type, count = slice_of(value)
            return [item_at(value, "[%d]" % i, start, type, i) for i in range(min(count, MOST_ITEMS))]

        return [part.Clone(name) for name, part in parts(value)]

    def num_children(self):
        return len(self.all)

    def has_children(self):
        return bool(self.all)

    def get_child_index(self, name):
        names = [child.GetName() for child in self.all]
        return names.index(name) if name in names else -1

    def get_child_at_index(self, i):
        return self.all[i] if 0 <= i < len(self.all) else None


def __lldb_init_module(debugger, _):
    own = " ".join('"%s"' % of for of in [OWN, *OF_RUST])
    debugger.HandleCommand("type summary add --category nozomi --no-value --expand -F %s.summary -x %s" % (__name__, own))
    debugger.HandleCommand("type synthetic add --category nozomi -l %s.Children -x %s" % (__name__, own))
    # A small number isn't a character.
    debugger.HandleCommand('type format add --category nozomi -f decimal "signed char" char')
    debugger.HandleCommand('type format add --category nozomi -f unsigned "unsigned char"')
    debugger.HandleCommand("type category enable nozomi")
