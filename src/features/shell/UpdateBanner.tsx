import { type ReactNode, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button, Dialog } from "@/ui/components";
import type { UpdaterResult } from "./useUpdater";

interface UpdateBannerProps {
  updater: UpdaterResult;
}

export function UpdateBanner({ updater }: UpdateBannerProps) {
  const { t } = useTranslation("common");
  const [isSummaryOpen, setIsSummaryOpen] = useState(false);

  if (updater.state === "idle" || updater.state === "done") return null;

  const isDownloading = updater.state === "downloading";
  const hasFailed = updater.state === "failed";

  return (
    <>
      <div className="flex items-center justify-center gap-3 px-4 text-m3-on-primary-container text-xs">
        {hasFailed ? (
          <span id="update-banner-error" role="alert">
            {t("updater.failed", { version: updater.version })}
          </span>
        ) : (
          <span>
            {isDownloading
              ? t("updater.downloading")
              : t("updater.available", { version: updater.version })}
          </span>
        )}
        {!isDownloading && updater.summary && (
          <BannerLink id="update-banner-summary" onClick={() => setIsSummaryOpen(true)}>
            {t("updater.summary")}
          </BannerLink>
        )}
        {!isDownloading && (
          <BannerLink id="update-banner-install" onClick={updater.install}>
            {t(hasFailed ? "action.retry" : "updater.install")}
          </BannerLink>
        )}
      </div>
      <UpdateSummaryDialog
        isOpen={isSummaryOpen}
        onClose={() => setIsSummaryOpen(false)}
        updater={updater}
      />
    </>
  );
}

interface BannerLinkProps {
  id: string;
  onClick: () => void;
  children: ReactNode;
}

function BannerLink({ id, onClick, children }: BannerLinkProps) {
  return (
    <button
      id={id}
      type="button"
      onClick={onClick}
      className="underline font-medium hover:opacity-80 cursor-pointer"
    >
      {children}
    </button>
  );
}

interface UpdateSummaryDialogProps {
  isOpen: boolean;
  onClose: () => void;
  updater: UpdaterResult;
}

function UpdateSummaryDialog({ isOpen, onClose, updater }: UpdateSummaryDialogProps) {
  const { t } = useTranslation("common");
  const paragraphs = updater.summary?.split(/\n\s*\n/) ?? [];

  return (
    <Dialog
      id="update-summary-dialog"
      isOpen={isOpen}
      onClose={onClose}
      title={t("updater.summary_title", { version: updater.version })}
      maxWidth="max-w-lg"
      actions={
        <>
          <Button id="update-summary-dismiss" variant="secondary" onClick={onClose}>
            {t("action.close")}
          </Button>
          <Button
            id="update-summary-install"
            variant="primary"
            onClick={() => {
              // UPD-012 — the banner says the rest.
              onClose();
              updater.install();
            }}
          >
            {t("updater.install")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 text-sm">
        {paragraphs.map((paragraph) => (
          <p key={paragraph}>{paragraph}</p>
        ))}
      </div>
    </Dialog>
  );
}
