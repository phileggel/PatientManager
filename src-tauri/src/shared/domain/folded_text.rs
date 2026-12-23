use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// A text as a user compares and orders it: case and accents ignored ("Élan" sits with
/// the E's). SQLite's NOCASE folds ASCII only.
pub(crate) fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

#[cfg(test)]
#[path = "folded_text_tests.rs"]
mod tests;
