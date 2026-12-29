use proc_macro::TokenStream;

/// Asks the C code while the program is compiled.
#[proc_macro_derive(Level)]
pub fn level(item: TokenStream) -> TokenStream {
    let name = item.into_iter().skip_while(|t| t.to_string() != "struct").nth(1).unwrap();
    let level = level::level();
    format!("impl ::level::Level for {name} {{ fn of_macro() -> i32 {{ {level} }} }}").parse().unwrap()
}
