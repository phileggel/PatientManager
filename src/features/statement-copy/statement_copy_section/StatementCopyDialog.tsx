import { CircleCheck } from "lucide-react";
import { type ReactNode, useEffect } from "react";
import { useTranslation } from "react-i18next";
import type { StatementCopy } from "@/bindings";
import { logger } from "@/infra/logger";
import { Button, Dialog, ErrorNotice } from "@/ui/components";
import type { StatementCopyView } from "./useStatementCopy";

interface StatementCopyDialogProps {
  view: StatementCopyView;
  isSaving: boolean;
  saveErrorKey: string | null;
  onSave: () => void;
  onClose: () => void;
}

const WIDTHS: Record<StatementCopyView["kind"], string> = {
  check: "max-w-4xl",
  saved: "max-w-lg",
  refused: "max-w-2xl",
  nothing: "max-w-lg",
};

/** The copy of a statement, read before it is saved, or why there is none (ASC). */
export function StatementCopyDialog({
  view,
  isSaving,
  saveErrorKey,
  onSave,
  onClose,
}: StatementCopyDialogProps) {
  const { t } = useTranslation("statement-copy");

  useEffect(() => {
    logger.info("[StatementCopyDialog] opened");
  }, []);

  return (
    <Dialog
      id="statement-copy-dialog"
      isOpen
      onClose={onClose}
      title={t("title")}
      maxWidth={WIDTHS[view.kind]}
      disableClose={isSaving}
      actions={
        view.kind === "check" ? (
          <>
            <Button
              id="statement-copy-cancel"
              variant="secondary"
              onClick={onClose}
              disabled={isSaving}
            >
              {t("cancel")}
            </Button>
            <Button
              id="statement-copy-save"
              variant="primary"
              onClick={onSave}
              loading={isSaving}
              disabled={isSaving}
            >
              {t("save")}
            </Button>
          </>
        ) : (
          <Button id="statement-copy-close" variant="primary" onClick={onClose}>
            {t("close")}
          </Button>
        )
      }
    >
      {view.kind === "check" && <CopyToCheck copy={view.copy} saveErrorKey={saveErrorKey} />}
      {view.kind === "saved" && (
        <output
          id="statement-copy-saved"
          className="flex items-start gap-3 rounded-xl bg-m3-surface-container-high p-4"
        >
          <CircleCheck size={20} className="mt-0.5 shrink-0 text-m3-primary" />
          <div className="flex flex-col gap-1 text-sm">
            <span className="text-m3-on-surface">
              {t("saved.file")} <span className="font-mono">{view.fileName}</span>
            </span>
            <span>{t("saved.send")}</span>
          </div>
        </output>
      )}
      {view.kind === "refused" && (
        <div className="flex flex-col gap-4">
          <ErrorNotice id="statement-copy-refused" title={t("refused.title")}>
            {t("refused.message")}
          </ErrorNotice>
          <Places
            label={t("refused.title")}
            rows={view.places.map(({ page, line, kind }) => ({
              id: `${page}-${line}-${kind}`,
              place: t("place", { page, line }),
              text: t(kind === "Name" ? "refused.name" : "refused.ssn"),
            }))}
          />
        </div>
      )}
      {view.kind === "nothing" && (
        <ErrorNotice id="statement-copy-nothing" title={t("nothing.title")}>
          {t("nothing.message")}
        </ErrorNotice>
      )}
    </Dialog>
  );
}

function CopyToCheck({ copy, saveErrorKey }: { copy: StatementCopy; saveErrorKey: string | null }) {
  const { t } = useTranslation("statement-copy");
  const unreadCount = copy.unread_lines.length;

  return (
    <div className="flex flex-col gap-5 text-sm leading-relaxed">
      <p>{t("check.intro")}</p>
      <p id="statement-copy-counts" className="text-m3-on-surface">
        {unreadCount === 0
          ? t("check.all_read", { count: copy.read_count })
          : t("check.some_unread", {
              read: t("check.read", { count: copy.read_count }),
              unread: t("check.unread", { count: unreadCount }),
            })}
      </p>
      {unreadCount > 0 && (
        <div className="flex flex-col gap-2">
          <Heading>{t("check.unread_title")}</Heading>
          <p>{t("check.unread_text")}</p>
          <Places
            label={t("check.unread_title")}
            rows={copy.unread_lines.map(({ page, line, text }) => ({
              id: `${page}-${line}`,
              place: t("place", { page, line }),
              text,
            }))}
          />
        </div>
      )}
      <div className="flex flex-col gap-2">
        <Heading>{t("check.copy_title")}</Heading>
        <ScrollArea label={t("check.copy_title")}>
          <pre id="statement-copy-text" className="font-mono text-xs leading-5 text-m3-on-surface">
            {copy.lines.join("\n")}
          </pre>
        </ScrollArea>
      </div>
      {saveErrorKey && (
        <ErrorNotice id="statement-copy-save-error" variant="text">
          {t(saveErrorKey)}
        </ErrorNotice>
      )}
    </div>
  );
}

function Heading({ children }: { children: ReactNode }) {
  return <h4 className="text-sm font-medium text-m3-on-surface">{children}</h4>;
}

/** What is too long for the window. WebKitGTK scrolls with the keyboard only what has the focus. */
function ScrollArea({ label, children }: { label: string; children: ReactNode }) {
  return (
    <section
      aria-label={label}
      // biome-ignore lint/a11y/noNoninteractiveTabindex: its content scrolls (#1131)
      tabIndex={0}
      className="max-h-56 overflow-auto rounded-xl bg-m3-surface-container-high p-3"
    >
      {children}
    </section>
  );
}

function Places({
  label,
  rows,
}: {
  label: string;
  rows: { id: string; place: string; text: string }[];
}) {
  return (
    <ScrollArea label={label}>
      <ul id="statement-copy-places" className="flex flex-col gap-1">
        {rows.map(({ id, place, text }) => (
          <li key={id} className="flex items-baseline gap-3 text-sm">
            <span className="w-32 shrink-0 text-m3-on-surface">{place}</span>
            <span className="font-mono text-xs break-all">{text}</span>
          </li>
        ))}
      </ul>
    </ScrollArea>
  );
}
