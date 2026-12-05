fn main() {
    // Debug and test builds keep element names, so the drag tests can find the
    // milestone columns and cards (ui_tests.rs). Release builds don't.
    let debug = std::env::var("PROFILE").map(|p| p != "release").unwrap_or(true);
    let config = slint_build::CompilerConfiguration::new().with_debug_info(debug);
    slint_build::compile_with_config("ui/app.slint", config).unwrap();
}
