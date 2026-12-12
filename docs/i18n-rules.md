# i18n Rules

## Translation file structure

Translation files live in `src/i18n/locales/{en,fr}/` (the gold layout, FE-1, moves them under `infra/i18n/`), one JSON file per domain (`common.json`, `bank.json`).

## What must be translated

All user-visible text in `.tsx` files must use `t("key")` from the i18n library. This includes:

- Button labels and action text
- Placeholder text in inputs
- Error messages and validation feedback
- Column headers and table labels
- Page titles and section headings
- Tooltip content

## What does NOT need translation

- Variable names, comments
- Logger and console calls
- `className` strings
- `id` and `data-*` attributes
- Date/time format strings (`"yyyy-MM-dd"`, etc.)
- URLs and file paths

## Key naming convention

Dot notation. A key says what its text is for, never the text: `auth.login_form.submit_button`. Its first segment is the domain, or `common` for what every feature shows; the number of segments is free. Every segment is in **snake_case**, never camelCase or kebab-case, except one that holds a backend value (an enum variant, an error code), spelled as the backend does. One key has one meaning.

## Cross-locale requirement

All locale files must carry the same key set. A key present in one locale but missing from another is a Critical finding.
