Something that `nozomi build --c` can't show to C.

What the `.nzi` lists is what C code can use. C has numbers, `bool`, pointers, and structs whose
fields are these. A `&Item` or a `&mut Item` in the `.nzi` is a pointer in C.

Wrong:

    val price_of : u32 -> Result<u64, String>

Right:

    /// Gives 0, or 1 if there is no such item.
    val price_of : u32 -> &mut u64 -> i32

A list is a pointer to the first item and a `usize`, which `C.list` turns into a `&Vector<T>`. A
generic function needs a line for each type that C uses, and what isn't for C doesn't have to be
in the `.nzi` at all.
