import { useEffect, useState } from "react";
import { logger } from "@/infra/logger";
import { useAwaitedList } from "./useAwaitedList";

/** Which list the page shows, and whether the ticked procedures are being paid. */
export function useDirectPaymentPage() {
  const [view, setView] = useState<"awaited" | "recorded">("awaited");
  const [isRecording, setIsRecording] = useState(false);
  const awaited = useAwaitedList();

  useEffect(() => {
    logger.info("[DirectPaymentPage] mounted");
  }, []);

  const closeRecorded = () => {
    awaited.untickAll();
    setIsRecording(false);
  };

  return { view, setView, isRecording, setIsRecording, awaited, closeRecorded };
}
