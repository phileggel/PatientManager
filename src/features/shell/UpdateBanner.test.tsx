import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n from "@/i18n/config";

vi.mock("@tauri-apps/plugin-process", () => ({ relaunch: vi.fn() }));
vi.mock("@tauri-apps/plugin-updater", () => ({ check: vi.fn() }));

import { soundService } from "@/ui/sound/soundService";
import { UpdateBanner } from "./UpdateBanner";
import { useUpdater } from "./useUpdater";

const FRENCH = "Vous pouvez enregistrer une copie anonyme d'un relevé de caisse.";
const ENGLISH = "You can save an anonymised copy of a fund statement.";

const FAILED = "La mise à jour v0.39.0 n'a pas pu être installée —";

const offered = () => screen.getAllByRole("button").map((button) => button.textContent);

const downloadAndInstall = vi.fn();

function Banner() {
  return <UpdateBanner updater={useUpdater()} />;
}

/** Shows the banner of an update whose `latest.json` holds these fields. */
async function offer(rawJson: Record<string, unknown>) {
  const update = { available: true, version: "0.39.0", rawJson, downloadAndInstall };
  vi.mocked(check).mockResolvedValue(update as unknown as Update);
  render(<Banner />);
  await screen.findByText("Mise à jour v0.39.0 disponible —");
}

/** Publishes version 0.40.0 once the banner has made its offer; gives its installation. */
function publishNewer() {
  const install = vi.fn().mockResolvedValue(undefined);
  const update = { available: true, version: "0.40.0", rawJson: {}, downloadAndInstall: install };
  vi.mocked(check).mockResolvedValue(update as unknown as Update);
  return install;
}

const click = (scope: { getByRole: typeof screen.getByRole }, name: string) =>
  userEvent.click(scope.getByRole("button", { name }));

describe("UpdateBanner", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    vi.stubEnv("PROD", true);
    downloadAndInstall.mockResolvedValue(undefined);
    await i18n.changeLanguage("fr");
  });

  afterEach(async () => {
    vi.unstubAllEnvs();
    await i18n.changeLanguage("en");
  });

  it("UPD-S1: shows the French summary, and closing it installs nothing", async () => {
    await offer({ summary: { fr: `${FRENCH}\n\nUn second point.`, en: ENGLISH } });
    await click(screen, "Nouveautés");

    const dialog = screen.getByRole("dialog", { name: "Nouveautés de la version 0.39.0" });
    const paragraphs = within(dialog).getAllByRole("paragraph");
    expect(paragraphs.map((p) => p.textContent)).toEqual([FRENCH, "Un second point."]);

    await userEvent.click(document.getElementById("update-summary-dismiss") as HTMLElement);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(downloadAndInstall).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Installer et redémarrer" })).toBeInTheDocument();
  });

  it("UPD-010: shows the English summary when the application is in English", async () => {
    await offer({ summary: { fr: FRENCH, en: ENGLISH } });
    await i18n.changeLanguage("en");
    await userEvent.click(await screen.findByRole("button", { name: "What's new" }));
    expect(screen.getByRole("dialog")).toHaveTextContent(ENGLISH);
  });

  it.each([
    { what: "UPD-S2: in English only", rawJson: { summary: { en: ENGLISH } } },
    { what: "UPD-011: of blanks", rawJson: { summary: { fr: " \n ", en: ENGLISH } } },
    { what: "that is no text", rawJson: { summary: { fr: 39 } } },
    { what: "without languages", rawJson: { summary: FRENCH } },
    { what: "that is null", rawJson: { summary: null } },
    { what: "that is absent", rawJson: {} },
  ])("offers the version alone with a summary $what", async ({ rawJson }) => {
    await offer(rawJson);
    expect(offered()).toEqual(["Installer et redémarrer"]);
  });

  it("UPD-012: installs from the summary, which closes", async () => {
    let finish = () => {};
    downloadAndInstall.mockReturnValue(
      new Promise<void>((resolve) => {
        finish = resolve;
      }),
    );
    await offer({ summary: { fr: FRENCH } });
    await click(screen, "Nouveautés");
    await click(within(screen.getByRole("dialog")), "Installer et redémarrer");

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("Téléchargement en cours...")).toBeInTheDocument();
    finish();
    await vi.waitFor(() => expect(relaunch).toHaveBeenCalledOnce());
  });

  it("UPD-012: a failed installation from the summary keeps the summary on offer", async () => {
    downloadAndInstall.mockRejectedValue(new Error("lost"));
    await offer({ summary: { fr: FRENCH } });
    await click(screen, "Nouveautés");
    await click(within(screen.getByRole("dialog")), "Installer et redémarrer");

    expect(await screen.findByText(FAILED)).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(offered()).toEqual(["Nouveautés", "Réessayer"]);
    expect(relaunch).not.toHaveBeenCalled();
  });

  it("UPD-S3: a failed download is said, and trying again installs the version", async () => {
    downloadAndInstall.mockRejectedValueOnce(new Error("lost"));
    await offer({});
    await click(screen, "Installer et redémarrer");
    expect(await screen.findByRole("alert")).toHaveTextContent(FAILED);
    expect(offered()).toEqual(["Réessayer"]);

    await click(screen, "Réessayer");

    await vi.waitFor(() => expect(relaunch).toHaveBeenCalledOnce());
    expect(screen.queryByText(FAILED)).toBeNull();
  });

  it("UPD-S4: a version withdrawn since the offer is said not to be installed", async () => {
    await offer({});
    vi.mocked(check).mockResolvedValue(null);

    await click(screen, "Installer et redémarrer");

    expect(await screen.findByText(FAILED)).toBeInTheDocument();
    expect(offered()).toEqual(["Réessayer"]);
    expect(relaunch).not.toHaveBeenCalled();
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("UPD-S5: a version newer than the one offered is the one installed", async () => {
    await offer({});
    const installNewer = publishNewer();

    await click(screen, "Installer et redémarrer");

    await vi.waitFor(() => expect(relaunch).toHaveBeenCalledOnce());
    expect(installNewer).toHaveBeenCalledOnce();
    expect(downloadAndInstall).not.toHaveBeenCalled();
  });

  it("UPD-014: a newer version that fails is the one named", async () => {
    await offer({});
    publishNewer().mockRejectedValue(new Error("lost"));

    await click(screen, "Installer et redémarrer");

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "La mise à jour v0.40.0 n'a pas pu être installée —",
    );
    expect(soundService.play).toHaveBeenCalledWith("refused");
  });

  it("UPD-013: an application that does not restart by itself counts as a failure", async () => {
    vi.mocked(relaunch).mockRejectedValueOnce(new Error("refused"));
    await offer({});

    await click(screen, "Installer et redémarrer");

    expect(await screen.findByText(FAILED)).toBeInTheDocument();
  });
});
