interface RecordedLinesNoticeProps {
  id: string;
  title: string;
  body: string;
}

/** #1156 — says that transfers of the statement are recorded already (BAS-055C, BAS-055F). */
export function RecordedLinesNotice({ id, title, body }: RecordedLinesNoticeProps) {
  return (
    <output
      id={id}
      className="block rounded-lg bg-m3-surface-container-high px-5 py-4 text-sm text-m3-on-surface"
    >
      <span className="block font-medium">{title}</span>
      <span className="mt-1 block text-m3-on-surface-variant">{body}</span>
    </output>
  );
}
