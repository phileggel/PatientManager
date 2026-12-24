/**
 * PdfGroupsNotice — names the groups of the statement that are not reconciled: not
 * read (FPA-074), left out (FPA-071) or already imported (FPA-051).
 * Presentational: the list comes from the backend, nothing is decided here.
 */
import type { AlreadyImportedPdfGroup, LeftOutPdfGroup, UnreadPdfGroup } from "@/bindings";
import { useFormatters } from "@/ui/format/formatters";

interface PdfGroupsNoticeProps {
  id: string;
  title: string;
  body: string;
  groups: (LeftOutPdfGroup | AlreadyImportedPdfGroup | UnreadPdfGroup)[];
}

export function PdfGroupsNotice({ id, title, body, groups }: PdfGroupsNoticeProps) {
  const { formatCurrency, formatDate } = useFormatters();

  if (groups.length === 0) return null;

  // Two payments may be alike in fund, date and total: the second of them is `-1`.
  const seen = new Map<string, number>();
  const rows = groups.map((group) => {
    const alike = `${group.fund_label}-${group.payment_date}-${group.total_amount}`;
    const before = seen.get(alike) ?? 0;
    seen.set(alike, before + 1);
    return { group, key: `${alike}-${before}` };
  });

  return (
    <output
      id={id}
      className="mb-4 block rounded-lg bg-m3-surface-container-high px-5 py-4 text-sm text-m3-on-surface"
    >
      <p className="font-medium">{title}</p>
      <ul className="mt-2 space-y-1">
        {rows.map(({ group, key }) => (
          <li key={key} className="tabular-nums">
            {group.fund_label} · {formatDate(group.payment_date)} ·{" "}
            {formatCurrency(group.total_amount)}
          </li>
        ))}
      </ul>
      <p className="mt-2 text-m3-on-surface-variant">{body}</p>
    </output>
  );
}
