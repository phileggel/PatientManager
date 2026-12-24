use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// A text as a user compares and orders it: case and accents ignored ("Élan" sits with
/// the E's). SQLite's NOCASE folds ASCII only.
pub(crate) fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
}

/// A text as its words alone, case and accents ignored: two texts with the same words
/// fold to the same one, however they are spaced.
pub(crate) fn fold_words(text: &str) -> String {
    fold(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "folded_text_tests.rs"]
mod tests;
