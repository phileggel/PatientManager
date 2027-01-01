import type { ReactNode } from "react";
import { SortIcon } from "./SortIcon";

interface SortableHeaderProps<Key extends string> {
  /** Of the button, which takes the focus. */
  id: string;
  children: ReactNode;
  column: Key;
  /** How the list is sorted now; no key and no direction, or `null`, in its own order. */
  sort: { key: Key | null; direction: "asc" | "desc" | null } | null;
  onSort: (column: Key) => void;
  /** Where the title sits; `end` is above numbers and dates on the right. */
  align?: "start" | "end";
  className?: string;
}

const ARIA_SORT = { asc: "ascending", desc: "descending" } as const;

/**
 * A column title that sorts its list, by a click or by the keyboard (#1213). Enter and
 * Space press the button, whose click reaches the cell, as one beside it does.
 */
export function SortableHeader<Key extends string>({
  id,
  children,
  column,
  sort,
  onSort,
  align = "start",
  className = "",
}: SortableHeaderProps<Key>) {
  const direction = sort?.key === column ? sort.direction : null;
  const isAtEnd = align === "end";
  return (
    <th
      className={`m3-th ${isAtEnd ? "text-right" : ""} ${className}`}
      aria-sort={direction ? ARIA_SORT[direction] : "none"}
      onClick={() => onSort(column)}
    >
      <button
        id={id}
        type="button"
        className={`flex w-full cursor-pointer items-center rounded-sm text-inherit uppercase tracking-wider focus-visible:outline-2 focus-visible:outline-offset-4 focus-visible:outline-m3-primary ${
          isAtEnd ? "justify-end text-right" : "text-left"
        }`}
      >
        {children}
        <SortIcon active={direction !== null} direction={direction} />
      </button>
    </th>
  );
}
