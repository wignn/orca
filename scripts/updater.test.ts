import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  checkForUpdates,
  dismissUpdaterBanner,
  downloadAndInstallUpdate,
  formatReleaseNotesPreview,
  getUpdaterState,
  resetUpdaterForTests,
  type UpdaterDownloadEvent,
} from "../src/lib/updater";
import { APP_VERSION } from "../src/lib/app-version";

beforeEach(() => {
  resetUpdaterForTests();
});

afterEach(() => {
  resetUpdaterForTests();
});

describe("app-version single source of truth", () => {
  test("exports the package.json version as the app version", () => {
    const packageJson = require("../package.json") as { version: string };
    expect(APP_VERSION).toBe(packageJson.version);
  });
});

describe("updater state machine", () => {
  test("checks available update and streams download + install progress", async () => {
    const installedOptions: Array<{ restartAfterInstall?: boolean } | undefined> = [];
    const seenStates: string[] = [];

    const result = await checkForUpdates({
      silent: true,
      checker: async () => ({
        available: true,
        currentVersion: "3.0.0",
        version: "3.1.0",
        body: "### Added\n- Auto updater panel\n- Live quote ticker fix",
        download: async (onEvent, options) => {
          expect(options?.timeout).toBe(300_000);
          onEvent?.({ event: "Started", data: { contentLength: 1000 } } as UpdaterDownloadEvent);
          seenStates.push(`${getUpdaterState().status}:${getUpdaterState().progressPercent}`);
          onEvent?.({ event: "Progress", data: { chunkLength: 500 } } as UpdaterDownloadEvent);
          seenStates.push(`${getUpdaterState().status}:${getUpdaterState().progressPercent}`);
          onEvent?.({ event: "Finished" } as UpdaterDownloadEvent);
          seenStates.push(`${getUpdaterState().status}:${getUpdaterState().progressPercent}`);
        },
        install: async (options) => {
          installedOptions.push(options);
        },
      }),
    });

    expect(result.status).toBe("available");
    expect(result.availableVersion).toBe("3.1.0");
    expect(result.dismissed).toBe(false);

    const installed = await downloadAndInstallUpdate();
    expect(installed).toBe(true);
    expect(seenStates).toEqual(["downloading:1", "downloading:50", "downloaded:100"]);
    expect(getUpdaterState().status).toBe("installing");
    expect(installedOptions).toEqual([{ restartAfterInstall: true }]);
  });

  test("handles up-to-date responses and dismisses cleanly", async () => {
    const result = await checkForUpdates({
      silent: false,
      checker: async () => null,
    });

    expect(result.status).toBe("up-to-date");
    expect(result.availableVersion).toBeUndefined();
    expect(await downloadAndInstallUpdate()).toBe(false);

    dismissUpdaterBanner();
    expect(getUpdaterState().dismissed).toBe(true);
  });

  test("keeps silent check failures flagged as silent so background checks stay quiet", async () => {
    const silentErr = await checkForUpdates({
      silent: true,
      checker: async () => {
        throw new Error("Network offline");
      },
    });
    expect(silentErr.status).toBe("error");
    expect(silentErr.silent).toBe(true);
    expect(silentErr.error).toBe("Network offline");

    const manualErr = await checkForUpdates({
      silent: false,
      checker: async () => {
        throw new Error("Timeout");
      },
    });
    expect(manualErr.status).toBe("error");
    expect(manualErr.silent).toBe(false);
    expect(manualErr.dismissed).toBe(false);
    expect(manualErr.error).toBe("Timeout");
  });

  test("formats concise release note bullets from markdown", () => {
    const notes = [
      "## [3.1.0] - 2026-12-06",
      "### Added",
      "- **Updater:** Automatic release sync (`1234567`)",
      "- Bug fix #2",
      "---",
      "- Third line",
      "- Fourth line",
    ].join("\n");

    expect(formatReleaseNotesPreview(notes, 3)).toEqual([
      "Updater: Automatic release sync (1234567)",
      "Bug fix #2",
      "Third line",
    ]);
  });
});
