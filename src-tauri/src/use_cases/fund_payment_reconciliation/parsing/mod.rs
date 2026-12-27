/// Data parsing and extraction modules
pub mod dates;
/// The fund and the patient of a line, told apart (FPA-032 to FPA-034).
mod line_names;
pub mod normalizer;
pub mod pdf_parser;
/// The amount a total line states, told from the number that ends its fund's name.
mod stated_total;
