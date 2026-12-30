pub fn folded(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    icu_normalizer::ComposingNormalizer::new_nfc()
        .normalize(&lower)
        .into_owned()
}
