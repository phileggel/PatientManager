import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { logger } from "@/infra/logger";
import { soundService } from "@/ui/sound/soundService";

const TAG = "[Updater]";

type UpdaterState = "idle" | "available" | "downloading" | "failed" | "done";

export interface UpdaterResult {
  state: UpdaterState;
  /** The version offered, or the one last tried (UPD-014). */
  version: string | null;
  /** The version's summary in the application's language; `null` without one. */
  summary: string | null;
  install: () => Promise<void>;
}

/**
 * UPD-010, UPD-011 — `latest.json` gives a summary per language:
 * `"summary": { "fr": "…", "en": "…" }`. Nothing checks it before it gets here.
 */
function summaryIn(language: string, rawJson: Record<string, unknown>): string | null {
  const summaries = rawJson.summary;
  if (typeof summaries !== "object" || summaries === null) return null;
  const text: unknown = (summaries as Record<string, unknown>)[language];
  return typeof text === "string" && text.trim() !== "" ? text.trim() : null;
}

export function useUpdater(): UpdaterResult {
  const { i18n } = useTranslation();
  const [state, setState] = useState<UpdaterState>("idle");
  const [version, setVersion] = useState<string | null>(null);
  const [rawJson, setRawJson] = useState<Record<string, unknown>>({});

  useEffect(() => {
    if (!import.meta.env.PROD) return;

    check()
      .then((update) => {
        if (update?.available) {
          logger.info(TAG, "update available", { version: update.version });
          setVersion(update.version);
          setRawJson(update.rawJson);
          setState("available");
        } else {
          logger.info(TAG, "app is up to date");
        }
      })
      .catch((err) => {
        logger.error(TAG, "update check failed", { err });
      });
  }, []);

  const install = useCallback(async () => {
    if (state !== "available" && state !== "failed") return;
    setState("downloading");
    try {
      const update = await check();
      if (!update?.available) {
        logger.warn(TAG, "no version offered any more");
        soundService.play("refused");
        setState("failed");
        return;
      }
      // UPD-015 — the latest version, which may be newer than the one offered.
      setVersion(update.version);
      setRawJson(update.rawJson);
      await update.downloadAndInstall();
      setState("done");
      await relaunch();
    } catch (err) {
      logger.error(TAG, "update install failed", { err });
      soundService.play("refused");
      setState("failed");
    }
  }, [state]);

  return { state, version, summary: summaryIn(i18n.language, rawJson), install };
}
