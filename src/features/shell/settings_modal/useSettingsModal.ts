import { useState } from "react";
import {
  areSoundsOn,
  getProcedureWindowDays,
  setProcedureWindowDays,
  setSoundsOn,
} from "@/infra/settings/store";
import { soundService } from "@/ui/sound/soundService";

/** The settings as the window shows them, kept only once saved. */
export function useSettingsModal(onClose: () => void) {
  const [windowDays, setWindowDays] = useState(() => String(getProcedureWindowDays()));
  const [hasSounds, setHasSounds] = useState(areSoundsOn);
  const [isInvalid, setIsInvalid] = useState(false);

  const save = () => {
    const parsed = Number(windowDays);
    if (!Number.isInteger(parsed) || parsed <= 0) {
      setIsInvalid(true);
      soundService.play("refused");
      return;
    }
    setProcedureWindowDays(parsed);
    setSoundsOn(hasSounds);
    onClose();
  };

  return {
    windowDays,
    setWindowDays: (typed: string) => {
      setWindowDays(typed);
      setIsInvalid(false);
    },
    isInvalid,
    hasSounds,
    setHasSounds,
    save,
  };
}
