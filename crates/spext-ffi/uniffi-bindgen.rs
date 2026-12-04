//! 生成 Swift 绑定：`cargo run --features bindgen --bin uniffi-bindgen -- generate --library <动态库> --language swift ...`
fn main() {
    uniffi::uniffi_bindgen_main()
}
