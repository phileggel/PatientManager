/** A category's name and its place in the amounts. */
export interface CategoryColumn {
  index: number;
  label: string;
}

/** The columns in the order of their names, the types without a category under `uncategorized`. */
export function toCategoryColumns(
  categories: (string | null)[],
  uncategorized: string,
): CategoryColumn[] {
  return categories
    .map((category, index) => ({ index, label: category ?? uncategorized }))
    .toSorted((a, b) => (a.label < b.label ? -1 : 1));
}
