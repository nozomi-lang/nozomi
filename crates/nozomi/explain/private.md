Another module keeps this for itself. If a module has an interface, a file such as
`vault.nzi`, everything that isn't listed there is private: a function, a method,
or the fields of a type.

Use what the interface lists, or add a `val` line to it to make this public.

Another package sees less: only what `src/lib.nzi` lists, and nothing of a module
without a `.nzi`. A line `package val …` is for the package itself.
