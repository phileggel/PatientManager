import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { RealDataPlace, StatementCopy } from "@/bindings";
import { logger } from "@/infra/logger";
import { toastService } from "@/ui/components/snackbar";
import { soundService } from "@/ui/sound/soundService";
import {
  discardStatementCopy,
  pickStatementCopyPath,
  pickStatementToCopyPath,
  prepareStatementCopy,
  saveStatementCopy,
} from "../gateway";
import { formatStatementCopyError } from "../shared/errorPresenter";

const TAG = "[useStatementCopy]";
const UNEXPECTED = "statement-copy:errors.unexpected";

/** What the window shows of a chosen statement. */
export type StatementCopyView =
  | { kind: "check"; copy: StatementCopy }
  | { kind: "saved"; fileName: string }
  | { kind: "refused"; places: RealDataPlace[] }
  | { kind: "nothing" };

/** Choose a statement, read its copy, save it. */
export function useStatementCopy() {
  const { t } = useTranslation("statement-copy");
  const [isPreparing, setIsPreparing] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [view, setView] = useState<StatementCopyView | null>(null);
  const [saveErrorKey, setSaveErrorKey] = useState<string | null>(null);

  const discard = useCallback(() => {
    discardStatementCopy().catch((error) => logger.error(TAG, "discard failed", { error }));
  }, []);

  // ASC-014 — closing the backup window gives the copy up too.
  useEffect(() => discard, [discard]);

  const close = () => {
    setView(null);
    discard();
  };

  const choose = async () => {
    try {
      const path = await pickStatementToCopyPath(t("pick_title"), t("pick_filter"));
      if (!path) return; // user cancelled

      setIsPreparing(true);
      setSaveErrorKey(null);
      const result = await prepareStatementCopy(path);
      if (result.success) {
        setView({ kind: "check", copy: result.data });
      } else if (result.error.code === "HoldsRealData") {
        soundService.play("refused");
        setView({ kind: "refused", places: result.error.places });
      } else if (result.error.code === "NothingToCopy") {
        soundService.play("refused");
        setView({ kind: "nothing" });
      } else {
        toastService.show("error", t(formatStatementCopyError(result.error).key));
      }
    } catch (error) {
      logger.error(TAG, "prepare failed", { error });
      toastService.show("error", t(UNEXPECTED));
    } finally {
      setIsPreparing(false);
    }
  };

  const save = async () => {
    try {
      const path = await pickStatementCopyPath(
        t("save_title"),
        `${t("file_name")}.txt`,
        t("save_filter"),
      );
      if (!path) return; // user cancelled

      setIsSaving(true);
      setSaveErrorKey(null);
      const result = await saveStatementCopy(path);
      if (result.success) {
        soundService.play("saved");
        setView({ kind: "saved", fileName: path.split(/[\\/]/).pop() ?? path });
      } else {
        soundService.play("refused");
        setSaveErrorKey(formatStatementCopyError(result.error).key);
      }
    } catch (error) {
      logger.error(TAG, "save failed", { error });
      soundService.play("refused");
      setSaveErrorKey(UNEXPECTED);
    } finally {
      setIsSaving(false);
    }
  };

  return { isPreparing, isSaving, view, saveErrorKey, choose, save, close };
}
