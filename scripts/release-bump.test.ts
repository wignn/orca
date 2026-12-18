import { describe, expect, test } from "bun:test";
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {
  buildChangelogEntry,
  bumpSemver,
  classifyCommits,
  parseSemver,
  runReleaseBump,
  updateCargoLockVersion,
  updateCargoTomlVersion,
  updateJsonVersion,
  updateWorkspaceCargoTomlVersion,
  upsertChangelog,
} from "./release-bump.mjs";

describe("release-bump semver helpers", () => {
  test("parses valid semver and rejects malformed versions", () => {
    expect(parseSemver("3.0.0")).toEqual({ major: 3, minor: 0, patch: 0 });
    expect(parseSemver("v12.4.9")).toEqual({ major: 12, minor: 4, patch: 9 });
    expect(() => parseSemver("3.0")).toThrow();
    expect(() => parseSemver("abc")).toThrow();
  });

  test("bumps major, minor, patch, initial, and none accurately", () => {
    expect(bumpSemver("2.0.1", "major")).toBe("3.0.0");
    expect(bumpSemver("3.0.0", "minor")).toBe("3.1.0");
    expect(bumpSemver("3.1.4", "patch")).toBe("3.1.5");
    expect(bumpSemver("3.0.0", "initial")).toBe("3.0.0");
    expect(bumpSemver("3.0.0", "none")).toBe("3.0.0");
  });
});

describe("classifyCommits", () => {
  test("promotes breaking changes to major, features to minor, fixes to patch", () => {
    const minorRun = classifyCommits([
      { hash: "1111111aaaa", subject: "fix(ui): align row badges" },
      { hash: "2222222bbbb", subject: "feat(discord): add Playing mode [skip ci]" },
    ]);
    expect(minorRun.bump).toBe("minor");
    expect(minorRun.sections.fixed).toEqual(["- **ui:** align row badges (`1111111`)"]);
    expect(minorRun.sections.added).toEqual(["- **discord:** add Playing mode (`2222222`)"]);

    const majorBang = classifyCommits([
      { hash: "3333333cccc", subject: "feat!: migrate updater endpoint" },
    ]);
    expect(majorBang.bump).toBe("major");
    expect(majorBang.sections.breaking).toEqual(["- migrate updater endpoint (`3333333`)"]);

    const majorFooter = classifyCommits([
      {
        hash: "4444444dddd",
        subject: "refactor(ipc): change payload",
        body: "Details here\n\nBREAKING CHANGE: removed legacy key",
      },
    ]);
    expect(majorFooter.bump).toBe("major");
    expect(majorFooter.sections.breaking).toHaveLength(1);
  });

  test("ignores release bot commits and [skip release] commits", () => {
    const res = classifyCommits([
      { hash: "aaaa111", subject: "chore(release): v3.0.0 [skip ci]" },
      { hash: "bbbb222", subject: "docs: tweak readme [skip release]" },
    ]);
    expect(res.bump).toBeNull();
    expect(res.sections.changed).toEqual([]);
  });
});

describe("changelog generation and stamping", () => {
  test("prepends generated entry before first existing version heading", () => {
    const existing = [
      "# Changelog",
      "",
      "Intro paragraph.",
      "",
      "## [3.0.0] - 2026-12-06",
      "",
      "### Added",
      "",
      "- Initial 3.0.0 release.",
      "",
    ].join("\n");

    const generated = buildChangelogEntry("3.1.0", "2026-12-07", {
      breaking: [],
      added: ["- **alerts:** support custom cooldown (`abcdef1`)"],
      fixed: [],
      performance: [],
      changed: [],
    });

    const { content, releaseNotes } = upsertChangelog(existing, "3.1.0", "2026-12-07", generated);
    expect(content.indexOf("## [3.1.0] - 2026-12-07")).toBeLessThan(
      content.indexOf("## [3.0.0] - 2026-12-06"),
    );
    expect(releaseNotes).toContain("### Added");
    expect(releaseNotes).toContain("support custom cooldown");
  });

  test("stamps existing Unreleased heading preserving curated release notes", () => {
    const existing = [
      "# Changelog",
      "",
      "## [3.0.0] - Unreleased",
      "",
      "### Added",
      "",
      "- Curated updater feature.",
      "",
      "## [2.0.1] - Unreleased",
      "",
      "- Older item.",
      "",
    ].join("\n");

    const { content, releaseNotes } = upsertChangelog(
      existing,
      "3.0.0",
      "2026-12-06",
      "## [3.0.0] - 2026-12-06\n",
    );

    expect(content).toContain("## [3.0.0] - 2026-12-06");
    expect(content).not.toContain("## [3.0.0] - Unreleased");
    expect(content).toContain("## [2.0.1] - Unreleased");
    expect(releaseNotes).toContain("Curated updater feature.");
    expect(releaseNotes).not.toContain("Older item.");
  });
});

describe("version file updaters", () => {
  test("updates Cargo.toml only inside [package] and not dependencies", () => {
    const toml = [
      "[package]",
      'name = "orca-enterprise"',
      'version = "2.0.1"',
      'description = "Terminal"',
      "",
      "[dependencies]",
      'tauri = { version = "2", features = [] }',
      'url = "2.5.9"',
      "",
    ].join("\n");

    const next = updateCargoTomlVersion(toml, "3.0.0");
    expect(next).toContain('[package]\nname = "orca-enterprise"\nversion = "3.0.0"');
    expect(next).toContain('tauri = { version = "2", features = [] }');
    expect(next).toContain('url = "2.5.9"');
  });

  test("updates Cargo.lock only for the orca-enterprise [[package]] entry", () => {
    const lock = [
      "[[package]]",
      'name = "other-crate"',
      'version = "2.0.1"',
      "",
      "[[package]]",
      'name = "orca-enterprise"',
      'version = "2.0.1"',
      'dependencies = ["tauri"]',
      "",
    ].join("\n");

    const next = updateCargoLockVersion(lock, "orca-enterprise", "3.0.0");
    expect(next).toContain('name = "other-crate"\nversion = "2.0.1"');
    expect(next).toContain('name = "orca-enterprise"\nversion = "3.0.0"');
  });

  test("updates JSON top-level version preserving formatting", () => {
    const json = '{\n  "name": "orca-enterprise",\n  "version": "2.0.1",\n  "private": true\n}\n';
    expect(updateJsonVersion(json, "3.0.0")).toBe(
      '{\n  "name": "orca-enterprise",\n  "version": "3.0.0",\n  "private": true\n}\n',
    );
  });

  test("updates root workspace Cargo.toml strictly inside [workspace.package] and syncs native crates in Cargo.lock", () => {
    const workspaceToml = [
      "[workspace]",
      'resolver = "2"',
      'members = ["crates/orca-core", "crates/orca-app"]',
      "",
      "[workspace.package]",
      'version = "3.0.2"',
      'edition = "2021"',
      "",
      "[workspace.dependencies]",
      'serde = { version = "1", features = ["derive"] }',
      "",
    ].join("\n");

    const updatedToml = updateWorkspaceCargoTomlVersion(workspaceToml, "3.1.0");
    expect(updatedToml).toContain('[workspace.package]\nversion = "3.1.0"');
    expect(updatedToml).toContain('serde = { version = "1", features = ["derive"] }');

    let lock = [
      "[[package]]",
      'name = "orca-core"',
      'version = "3.0.2"',
      "",
      "[[package]]",
      'name = "orca-app"',
      'version = "3.0.2"',
      "",
      "[[package]]",
      'name = "egui"',
      'version = "0.37.0"',
      "",
    ].join("\n");

    for (const pkg of ["orca-core", "orca-app", "orca-enterprise"]) {
      if (lock.includes(`name = "${pkg}"`)) {
        lock = updateCargoLockVersion(lock, pkg, "3.1.0");
      }
    }
    expect(lock).toContain('name = "orca-core"\nversion = "3.1.0"');
    expect(lock).toContain('name = "orca-app"\nversion = "3.1.0"');
    expect(lock).toContain('name = "egui"\nversion = "0.37.0"');
  });
});

describe("tag-triggered release mode", () => {
  test("validates matching workspace version, extracts curated notes without mutating files, and rejects mismatches", () => {
    const tempDir = fs.mkdtempSync(path.join(os.tmpdir(), "orca-tag-release-"));
    try {
      const run = (cmd, args) =>
        execFileSync(cmd, args, { cwd: tempDir, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

      run("git", ["init"]);
      run("git", ["config", "user.name", "ORCA Test"]);
      run("git", ["config", "user.email", "test@example.com"]);

      fs.writeFileSync(
        path.join(tempDir, "Cargo.toml"),
        '[workspace]\nresolver = "2"\nmembers = []\n\n[workspace.package]\nversion = "3.0.4"\n',
        "utf8",
      );
      fs.writeFileSync(
        path.join(tempDir, "CHANGELOG.md"),
        "# Changelog\n\n## [3.0.4] - 2026-12-18\n\n### Fixed\n\n- Prior release.\n",
        "utf8",
      );
      run("git", ["add", "."]);
      run("git", ["commit", "-m", "chore: initial 3.0.4"]);
      run("git", ["tag", "-a", "v3.0.4", "-m", "Release v3.0.4"]);

      fs.writeFileSync(
        path.join(tempDir, "Cargo.toml"),
        '[workspace]\nresolver = "2"\nmembers = []\n\n[workspace.package]\nversion = "3.1.0"\n',
        "utf8",
      );
      const changelog310 =
        "# Changelog\n\n## [3.1.0] - 2026-12-18\n\n### Added\n\n- TradingView-style startup update splash.\n\n## [3.0.4] - 2026-12-18\n\n### Fixed\n\n- Prior release.\n";
      fs.writeFileSync(path.join(tempDir, "CHANGELOG.md"), changelog310, "utf8");
      run("git", ["add", "."]);
      run("git", ["commit", "-m", "feat(app): bump to 3.1.0"]);
      run("git", ["tag", "-a", "v3.1.0", "-m", "Release v3.1.0"]);

      const notesOut = path.join(tempDir, "out", "release-notes.md");
      const res = runReleaseBump({
        bump: "tag",
        tag: "v3.1.0",
        dryRun: true,
        rootDir: tempDir,
        notesOut,
      });

      expect(res.shouldRelease).toBe(true);
      expect(res.nextVersion).toBe("3.1.0");
      expect(res.tag).toBe("v3.1.0");
      expect(res.bumpType).toBe("tag");
      expect(res.releaseNotes).toContain("TradingView-style startup update splash.");
      expect(res.releaseNotes).not.toContain("Prior release.");
      expect(fs.readFileSync(notesOut, "utf8")).toContain("TradingView-style startup update splash.");
      expect(fs.readFileSync(path.join(tempDir, "CHANGELOG.md"), "utf8")).toBe(changelog310);

      expect(() =>
        runReleaseBump({
          bump: "tag",
          tag: "v3.2.0",
          dryRun: true,
          rootDir: tempDir,
        }),
      ).toThrow('Tag "v3.2.0" does not match workspace version "3.1.0"');
    } finally {
      fs.rmSync(tempDir, { recursive: true, force: true });
    }
  });
});
