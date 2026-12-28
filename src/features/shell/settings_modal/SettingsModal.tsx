import { Play } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Dialog, Switch } from "@/ui/components";
import { Button } from "@/ui/components/button";
import { soundService } from "@/ui/sound/soundService";
import { useSettingsModal } from "./useSettingsModal";

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
}

/**
 * The application settings dialog: the bank-reconciliation procedure display
 * window, in days (BAS-118B), and the sounds (SND-020, SND-021).
 * Save validates inline (positive integer) and persists via the settings
 * store; an invalid value never persists and keeps the dialog open.
 */
export function SettingsModal({ isOpen, onClose }: SettingsModalProps) {
  const { t } = useTranslation("common");
  const { windowDays, setWindowDays, isInvalid, hasSounds, setHasSounds, save } =
    useSettingsModal(onClose);

  return (
    <Dialog
      id="settings-modal"
      isOpen={isOpen}
      onClose={onClose}
      title={t("settings.title")}
      maxWidth="max-w-md"
    >
      <form
        id="settings-form"
        className="flex flex-col gap-4 pb-2"
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          save();
        }}
      >
        <div className="flex items-center gap-3">
          <label htmlFor="settings-window-days-input" className="text-sm text-m3-on-surface flex-1">
            {t("settings.window_days_label")}
          </label>
          <input
            id="settings-window-days-input"
            type="number"
            min={1}
            step={1}
            value={windowDays}
            onChange={(e) => setWindowDays(e.target.value)}
            className="w-24 rounded-lg border border-m3-outline bg-m3-surface-container-high px-3 py-2 text-sm text-m3-on-surface"
          />
          <span className="text-sm text-m3-on-surface-variant">
            {t("settings.window_days_unit")}
          </span>
        </div>

        <p className="text-xs text-m3-on-surface-variant">{t("settings.window_days_help")}</p>

        {isInvalid && (
          <p id="settings-error" role="alert" className="text-sm text-m3-error">
            {t("settings.window_days_invalid")}
          </p>
        )}

        <div id="settings-sounds" className="flex flex-col gap-3 pt-2">
          <Switch
            id="settings-sounds-switch"
            checked={hasSounds}
            onChange={setHasSounds}
            label={t("settings.sounds.label")}
          />
          <p className="text-xs text-m3-on-surface-variant">{t("settings.sounds.help")}</p>
          <div className="flex gap-2">
            {(["saved", "refused"] as const).map((sound) => (
              <Button
                key={sound}
                id={`settings-sound-${sound}`}
                size="sm"
                variant="outline"
                icon={<Play size={14} />}
                disabled={!hasSounds}
                aria-label={t(`settings.sounds.listen_${sound}`)}
                onClick={() => soundService.listen(sound)}
              >
                {t(`settings.sounds.${sound}`)}
              </Button>
            ))}
          </div>
        </div>

        <div className="flex items-center justify-end gap-2 pt-2">
          <Button id="settings-cancel" variant="secondary" onClick={onClose}>
            {t("settings.cancel")}
          </Button>
          <Button id="settings-save" form="settings-form" variant="primary" type="submit">
            {t("settings.save")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
