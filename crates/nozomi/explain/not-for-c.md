Something that `nozomi build --c` can't show to C.

What the `.nzi` lists is what C code can use. C has numbers, `bool`, pointers, and structs whose
fields are these. A `&Item` or a `&mut Item` in the `.nzi` is a pointer in C, and a `&String` or a
`&Vector<T>` is a pointer and a length. A struct that the `.nzi` lists without its fields can have
anything in it: C only gets a pointer to it.

Wrong:

    val price_of : u32 -> Result<u64, String>

Right:

    /// Gives 0, or 1 if there is no such item.
    val price_of : u32 -> &mut u64 -> i32

A function can't give C a text or a list. It takes a `*mut u8` and a `usize`, the space that C has
for it, and writes it there. A generic function needs a line for each type that C uses, and what
isn't for C doesn't have to be in the `.nzi` at all.
