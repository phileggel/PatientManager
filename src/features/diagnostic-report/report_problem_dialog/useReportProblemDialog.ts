import { useEffect, useState } from "react";
import { logger } from "@/infra/logger";
import { reportProblem } from "@/ui/components/error";
import { soundService } from "@/ui/sound/soundService";
import { useDiagnosticReport } from "../shared/useDiagnosticReport";

/** Whether the window is open: the action of any error message opens it. */
export function useReportProblemDialog() {
  const [isOpen, setIsOpen] = useState(false);

  useEffect(() => reportProblem.subscribe(() => setIsOpen(true)), []);

  return { isOpen, close: () => setIsOpen(false) };
}

/** One opening of the window: a refused place is said in it, and another can be chosen. */
export function useReportProblemWindow() {
  const [errorKey, setErrorKey] = useState<string | null>(null);
  const { isGenerating, saved, generate } = useDiagnosticReport((key) => {
    soundService.play("refused");
    setErrorKey(key);
  });

  useEffect(() => {
    logger.info("[ReportProblemDialog] opened");
  }, []);

  const save = () => {
    setErrorKey(null);
    void generate();
  };

  return { errorKey, isGenerating, saved, save };
}
