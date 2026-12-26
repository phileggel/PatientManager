use std::collections::{BTreeSet, HashMap, HashSet};

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// A stretch of a name: a run of letters, a run of digits, or what stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece<'a> {
    Word(&'a str),
    Number(&'a str),
    Kept(&'a str),
}

/// ASC-016 — kept wherever they are, whatever their case.
const KEPT_WORDS: [&str; 3] = ["cpam", "mutuelle", "caisse"];
/// ASC-016 — no replacement is one of these.
const NEVER_DRAWN: [&str; 5] = ["cpam", "mutuelle", "caisse", "la", "n"];

const VOWELS: &str = "aeiou";
const CONSONANTS: &str = "bcdfghjklmnpqrstvwxz";
const ALL_LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";
const DIGITS: &str = "0123456789";

/// How many times one value is drawn, then the whole set, before giving up. The whole set
/// is drawn again when the last value finds nothing left but itself.
const DRAWS_PER_VALUE: usize = 200;
const DRAWS_OF_THE_SET: usize = 100;

fn is_letter(c: char) -> bool {
    c.is_alphabetic() || is_combining_mark(c)
}

/// The text cut where it stops holding what `is_inside` says.
fn split_run(text: &str, is_inside: fn(char) -> bool) -> (&str, &str) {
    let end = text.find(|c| !is_inside(c)).unwrap_or(text.len());
    text.split_at_checked(end).unwrap_or((text, ""))
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut pieces = Vec::new();
    let mut left = text;
    while let Some(first) = left.chars().next() {
        let (piece, rest) = if is_letter(first) {
            let (word, rest) = split_run(left, is_letter);
            let is_kept = is_kept_word(word, rest);
            (
                if is_kept {
                    Piece::Kept(word)
                } else {
                    Piece::Word(word)
                },
                rest,
            )
        } else if first.is_numeric() {
            let (number, rest) = split_run(left, char::is_numeric);
            (Piece::Number(number), rest)
        } else {
            let (other, rest) = split_run(left, |c| !is_letter(c) && !c.is_numeric());
            (Piece::Kept(other), rest)
        };
        pieces.push(piece);
        left = rest;
    }
    pieces
}

/// ASC-016 — whether a word is kept, given what follows it.
fn is_kept_word(word: &str, rest: &str) -> bool {
    let word = word.to_lowercase();
    match word.as_str() {
        "la" => {
            let next = rest.trim_start();
            next.len() < rest.len() && split_run(next, is_letter).0.to_lowercase() == "caisse"
        }
        "n" => rest
            .strip_prefix('°')
            .is_some_and(|after| after.trim_start().starts_with(char::is_numeric)),
        _ => KEPT_WORDS.contains(&word.as_str()),
    }
}

/// A letter as it is written: the letter itself, its accents and its case.
struct Letter {
    base: char,
    marks: String,
    is_upper: bool,
}

fn letters(word: &str) -> Vec<Letter> {
    let mut letters: Vec<Letter> = Vec::new();
    for c in word.nfd() {
        match letters.last_mut() {
            Some(letter) if is_combining_mark(c) => letter.marks.push(c),
            _ => letters.push(Letter {
                base: c.to_lowercase().next().unwrap_or(c),
                marks: String::new(),
                is_upper: c.is_uppercase(),
            }),
        }
    }
    letters
}

/// A word whatever its case and accents (ASC-011).
fn word_key(word: &str) -> String {
    letters(word).iter().map(|letter| letter.base).collect()
}

/// A letter with the accents and the case of another.
fn dressed(base: char, like: &Letter) -> String {
    let base = if like.is_upper {
        base.to_ascii_uppercase()
    } else {
        base
    };
    [base].into_iter().chain(like.marks.chars()).nfc().collect()
}

/// The words and the numbers no replacement may be (ASC-013).
#[derive(Debug, Default)]
pub(super) struct Forbidden {
    words: HashSet<String>,
    numbers: HashSet<String>,
}

impl Forbidden {
    pub(super) fn of<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        let mut forbidden = Self::default();
        for piece in texts.into_iter().flat_map(pieces) {
            match piece {
                Piece::Word(word) => {
                    forbidden.words.insert(word_key(word));
                }
                Piece::Number(number) => {
                    forbidden.numbers.insert(number.to_string());
                }
                Piece::Kept(_) => {}
            }
        }
        forbidden
    }
}

/// The accents a letter of a word carries in its spellings: a replacement takes them all.
#[derive(Default)]
struct Position {
    spellings: BTreeSet<(String, bool)>,
}

impl Position {
    /// The letters of `among` that can be written with these accents, as one character.
    fn letters_of(&self, among: &str) -> Vec<char> {
        (among.chars())
            .filter(|base| {
                self.spellings.iter().all(|(marks, is_upper)| {
                    let like = Letter {
                        base: *base,
                        marks: marks.clone(),
                        is_upper: *is_upper,
                    };
                    dressed(*base, &like).chars().count() == 1
                })
            })
            .collect()
    }

    fn draw(&self, preferred: &str, dice: &mut Dice) -> char {
        let found = [preferred, ALL_LETTERS]
            .into_iter()
            .map(|among| self.letters_of(among))
            .find(|letters| !letters.is_empty())
            .unwrap_or_else(|| ALL_LETTERS.chars().collect());
        dice.pick(&found)
    }
}

/// The invented values of one copy (ASC-011 to ASC-014). Nothing keeps it once the copy
/// is made.
pub(super) struct Replacements {
    words: HashMap<String, String>,
    numbers: HashMap<String, String>,
}

impl Replacements {
    /// Draws the replacement of each word and number of `texts`; `None` when there are too
    /// many short ones for each to have its own.
    pub(super) fn draw<'a>(
        texts: impl IntoIterator<Item = &'a str>,
        forbidden: &Forbidden,
    ) -> Option<Self> {
        let mut words: HashMap<String, Vec<Position>> = HashMap::new();
        let mut numbers: HashSet<&str> = HashSet::new();
        for piece in texts.into_iter().flat_map(pieces) {
            match piece {
                Piece::Word(word) => {
                    let letters = letters(word);
                    let key = letters.iter().map(|letter| letter.base).collect();
                    let positions = words
                        .entry(key)
                        .or_insert_with(|| letters.iter().map(|_| Position::default()).collect());
                    for (position, letter) in positions.iter_mut().zip(letters) {
                        position.spellings.insert((letter.marks, letter.is_upper));
                    }
                }
                Piece::Number(number) => {
                    numbers.insert(number);
                }
                Piece::Kept(_) => {}
            }
        }
        let mut dice = Dice::default();
        Some(Self {
            words: draw_set(words.iter(), |(key, positions)| {
                let drawn = draw_word(positions, &mut dice);
                let is_free = drawn != **key
                    && !NEVER_DRAWN.contains(&drawn.as_str())
                    && (positions.len() < 2 || !forbidden.words.contains(&drawn));
                is_free.then(|| ((*key).clone(), drawn))
            })?,
            numbers: draw_set(numbers.iter(), |real| {
                let digits: Vec<char> = DIGITS.chars().collect();
                let drawn: String = real.chars().map(|_| dice.pick(&digits)).collect();
                let is_free = drawn != **real
                    && (real.chars().count() < 3 || !forbidden.numbers.contains(&drawn));
                is_free.then(|| ((*real).to_string(), drawn))
            })?,
        })
    }

    pub(super) fn apply(&self, text: &str) -> String {
        pieces(text)
            .into_iter()
            .map(|piece| match piece {
                Piece::Kept(kept) => kept.to_string(),
                // A value not drawn would be a fault: its shape is all that is left of it.
                Piece::Number(real) => (self.numbers.get(real).cloned())
                    .unwrap_or_else(|| "9".repeat(real.chars().count())),
                Piece::Word(real) => {
                    let letters = letters(real);
                    let drawn = self.words.get(&word_key(real));
                    let bases = drawn.map(String::as_str).unwrap_or_default().chars();
                    let written: String = (letters.iter())
                        .zip(bases.chain(std::iter::repeat('x')))
                        .map(|(letter, base)| dressed(base, letter))
                        .collect();
                    // Written as the real one: an accent apart from its letter stays apart.
                    if real.chars().any(is_combining_mark) {
                        written.nfd().collect()
                    } else {
                        written
                    }
                }
            })
            .collect()
    }
}

/// Vowels and consonants in turn, from either: a name that can be read, whose vowels say
/// nothing of the real one's.
fn draw_word(positions: &[Position], dice: &mut Dice) -> String {
    let is_short = positions.len() < 3;
    let mut is_vowel = dice.pick(&[true, false]);
    (positions.iter())
        .map(|position| {
            is_vowel = !is_vowel;
            let preferred = match (is_short, is_vowel) {
                (true, _) => ALL_LETTERS,
                (false, true) => VOWELS,
                (false, false) => CONSONANTS,
            };
            position.draw(preferred, dice)
        })
        .collect()
}

/// One replacement for each value, none shared.
fn draw_set<T>(
    values: impl Iterator<Item = T> + Clone,
    mut draw: impl FnMut(&T) -> Option<(String, String)>,
) -> Option<HashMap<String, String>> {
    (0..DRAWS_OF_THE_SET).find_map(|_| {
        let mut taken = HashSet::new();
        values
            .clone()
            .map(|value| {
                (0..DRAWS_PER_VALUE)
                    .find_map(|_| draw(&value).filter(|(_, drawn)| taken.insert(drawn.clone())))
            })
            .collect()
    })
}

/// Random picks out of the system's randomness, which the v4 UUIDs give.
#[derive(Default)]
struct Dice {
    bytes: Vec<u8>,
}

impl Dice {
    fn byte(&mut self) -> u8 {
        if self.bytes.is_empty() {
            // Bytes 6 and 8 of a v4 UUID carry fixed bits.
            self.bytes = (uuid::Uuid::new_v4().into_bytes().into_iter().enumerate())
                .filter(|(i, _)| *i != 6 && *i != 8)
                .map(|(_, byte)| byte)
                .collect();
        }
        self.bytes.pop().unwrap_or_default()
    }

    /// `among` is never empty.
    fn pick<T: Copy + Default>(&mut self, among: &[T]) -> T {
        let drawn = usize::from(self.byte()) * 256 + usize::from(self.byte());
        (among.iter())
            .cycle()
            .nth(drawn % among.len().max(1))
            .copied()
            .unwrap_or_default()
    }
}
