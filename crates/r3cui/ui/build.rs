fn main() {
    // No context: a string is translated once, wherever it is, and the app's `i18n::tr` finds it by the same key.
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("../translations")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("app.slint", config).expect("compile slint");
}
