
// Stops a program for `x86-64-v3` on an older processor with words, and not at the
// first instruction that it doesn't have. This runs before `main` and before Rust's
// own start. It is all assembly, because compiled Rust may use those instructions.
#[cfg(target_arch = "x86_64")]
macro_rules! check_cpu {
    // `$list` has the functions that the system calls first. The numbers are for
    // writing and for ending.
    ($list:literal, $write:literal, $exit:literal) => {
        std::arch::global_asm!(
            ".text",
            "nz_check_cpu:",
            "push rbx",
            "xor eax, eax",
            "cpuid",
            "cmp eax, 7",
            "jb 3f",
            // SSE3, SSSE3, FMA, CMPXCHG16B, SSE4.1, SSE4.2, MOVBE, POPCNT, OSXSAVE,
            // AVX and F16C.
            "mov eax, 1",
            "xor ecx, ecx",
            "cpuid",
            "and ecx, 0x38d83201",
            "cmp ecx, 0x38d83201",
            "jne 3f",
            // Does the system keep the registers of AVX?
            "xor ecx, ecx",
            "xgetbv",
            "and eax, 6",
            "cmp eax, 6",
            "jne 3f",
            // BMI1, AVX2 and BMI2.
            "mov eax, 7",
            "xor ecx, ecx",
            "cpuid",
            "and ebx, 0x128",
            "cmp ebx, 0x128",
            "jne 3f",
            // LAHF and LZCNT.
            "mov eax, 0x80000001",
            "cpuid",
            "and ecx, 0x21",
            "cmp ecx, 0x21",
            "jne 3f",
            "pop rbx",
            "ret",
            "3:",
            "lea rsi, [rip + 4f]",
            "lea rdx, [rip + 5f]",
            "sub rdx, rsi",
            "mov edi, 2",
            concat!("mov eax, ", $write),
            "syscall",
            "mov edi, 1",
            concat!("mov eax, ", $exit),
            "syscall",
            "4:",
            ".ascii \"error: this program needs a processor with AVX2 (x86-64-v3), and this one has none\\n\"",
            ".ascii \"  help: `nozomi build --target-cpu=x86-64` makes a program for every x86-64 processor\\n\"",
            "5:",
            $list,
            ".p2align 3",
            ".quad nz_check_cpu",
            ".text",
        );
    };
}
#[cfg(all(target_arch = "x86_64", target_os = "macos"))]
check_cpu!(".section __DATA,__mod_init_func,mod_init_funcs", "0x2000004", "0x2000001");
// The number puts it before the same of any Rust crate.
#[cfg(all(target_arch = "x86_64", target_os = "linux"))]
check_cpu!(".section .init_array.00001,\"aw\",@init_array", "1", "231");
