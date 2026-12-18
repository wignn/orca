import { describe, expect, test } from "bun:test";
import { buildReleaseManifest } from "./generate-release-manifest.mjs";

describe("generate-release-manifest", () => {
  test("builds valid updater manifest with HTTPS GitHub download URLs", () => {
    const manifest = buildReleaseManifest({
      version: "v3.0.3",
      tag: "v3.0.3",
      repo: "wignn/orca-enterprise-releases",
      notes: "### Added\n- Native updater pipeline",
      pubDate: "2026-12-18T00:00:00Z",
      platforms: [
        {
          key: "windows-x86_64",
          assetName: "ORCA-Enterprise_3.0.3_x64-setup.exe",
          signature: "dW50cnVzdGVkIGNvbW1lbnQ6IHN0YWdlZCBzaWduYXR1cmU=",
        },
        {
          key: "windows-x86_64-nsis",
          assetName: "ORCA-Enterprise_3.0.3_x64-setup.exe",
          signature: "dW50cnVzdGVkIGNvbW1lbnQ6IHN0YWdlZCBzaWduYXR1cmU=",
        },
      ],
    });

    expect(manifest.version).toBe("3.0.3");
    expect(manifest.pub_date).toBe("2026-12-18T00:00:00Z");
    expect(manifest.notes).toContain("Native updater pipeline");
    expect(manifest.platforms["windows-x86_64"].url).toBe(
      "https://github.com/wignn/orca-enterprise-releases/releases/download/v3.0.3/ORCA-Enterprise_3.0.3_x64-setup.exe",
    );
    expect(manifest.platforms["windows-x86_64-nsis"].signature).toBe(
      "dW50cnVzdGVkIGNvbW1lbnQ6IHN0YWdlZCBzaWduYXR1cmU=",
    );
  });

  test("rejects missing signature, malformed semver, or empty platforms", () => {
    expect(() =>
      buildReleaseManifest({
        version: "bad",
        platforms: [{ key: "windows-x86_64", assetName: "a.exe", signature: "sig" }],
      }),
    ).toThrow();

    expect(() =>
      buildReleaseManifest({
        version: "3.0.3",
        platforms: [{ key: "windows-x86_64", assetName: "a.exe", signature: "   " }],
      }),
    ).toThrow();

    expect(() =>
      buildReleaseManifest({
        version: "3.0.3",
        platforms: [],
      }),
    ).toThrow();
  });
});
