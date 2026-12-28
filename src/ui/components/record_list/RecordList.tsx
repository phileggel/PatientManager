import type { ReactNode } from "react";

interface RecordListItem {
  id: string;
  name: ReactNode;
  /** What is known of it, a line each. */
  lines: ReactNode[];
  action?: ReactNode;
}

interface RecordListProps {
  /** Stable prefix of the items' ids; F25. */
  idPrefix: string;
  records: RecordListItem[];
}

/** Records a question is about, a card each. */
export function RecordList({ idPrefix, records }: RecordListProps) {
  return (
    <ul className="flex flex-col gap-2">
      {records.map(({ id, name, lines, action }) => (
        <li
          key={id}
          id={`${idPrefix}-${id}`}
          className="flex items-center gap-3 rounded-xl bg-m3-surface-container-high p-4"
        >
          <div className="flex-1 flex flex-col gap-0.5">
            <span className="text-sm font-medium text-m3-on-surface">{name}</span>
            {lines.map((line, index) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: a record's lines keep their order.
              <span key={index} className="text-xs text-m3-on-surface-variant">
                {line}
              </span>
            ))}
          </div>
          {action}
        </li>
      ))}
    </ul>
  );
}
