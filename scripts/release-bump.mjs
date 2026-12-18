import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

/**
 * Parse a `X.Y.Z` (or `vX.Y.Z`) semver string into numeric components.
 * @param {string} raw
 * @returns {{ major: number; minor: number; patch: number }}
 */
export function parseSemver(raw) {
  const clean = String(raw || "").trim().replace(/^v/i, "");
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(clean);
  if (!match) {
    throw new Error(`Invalid semantic version: "${raw}"`);
  }
  return {
    major: Number(match[1]),
    minor: Number(match[2]),
    patch: Number(match[3]),
  };
}

/**
 * Compare two semver strings; returns >0 if a > b, <0 if a < b, 0 if equal.
 */
function compareSemver(a, b) {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (pa.major !== pb.major) return pa.major - pb.major;
  if (pa.minor !== pb.minor) return pa.minor - pb.minor;
  return pa.patch - pb.patch;
}

/**
 * Increment a semver string by `major`, `minor`, `patch`, or keep unchanged for `none`/`initial`.
 * @param {string} version
 * @param {"major" | "minor" | "patch" | "none" | "initial"} level
 * @returns {string}
 */
export function bumpSemver(version, level) {
  const { major, minor, patch } = parseSemver(version);
  switch (level) {
    case "major":
      return `${major + 1}.0.0`;
    case "minor":
      return `${major}.${minor + 1}.0`;
    case "patch":
      return `${major}.${minor}.${patch + 1}`;
    case "none":
    case "initial":
      return `${major}.${minor}.${patch}`;
    default:
      throw new Error(`Unsupported bump level: "${level}"`);
  }
}

function isReleaseBotCommit(subject, body = "") {
  const s = String(subject || "").trim();
  const b = String(body || "");
  if (/^chore\(release\):/i.test(s)) return true;
  if (/\[skip release\]/i.test(s) || /\[skip release\]/i.test(b)) return true;
  return false;
}

function formatCommitBullet(subject, hash) {
  const clean = String(subject || "")
    .replace(/\s*\[skip (?:ci|release)\]\s*/gi, " ")
    .replace(/\s+/g, " ")
    .trim();
  const shortHash = String(hash || "").trim().slice(0, 7);
  const convMatch = /^[a-z]+(?:\(([^)]+)\))?!?:\s*(.+)$/i.exec(clean);
  let text = clean;
  if (convMatch) {
    const scope = convMatch[1]?.trim();
    const desc = convMatch[2].trim();
    text = scope ? `**${scope}:** ${desc}` : desc;
  }
  return shortHash ? `- ${text} (\`${shortHash}\`)` : `- ${text}`;
}

/**
 * Classify git commits using Conventional Commits rules.
 * @param {Array<{ hash?: string; subject: string; body?: string }>} commits
 */
export function classifyCommits(commits) {
  const sections = {
    breaking: /** @type {string[]} */ ([]),
    added: /** @type {string[]} */ ([]),
    fixed: /** @type {string[]} */ ([]),
    performance: /** @type {string[]} */ ([]),
    changed: /** @type {string[]} */ ([]),
  };

  /** @type {"major" | "minor" | "patch" | null} */
  let bump = null;
  const upgradeBump = (candidate) => {
    const rank = { major: 3, minor: 2, patch: 1 };
    if (!bump || rank[candidate] > rank[bump]) {
      bump = candidate;
    }
  };

  for (const commit of commits || []) {
    const subject = String(commit?.subject || "").trim();
    const body = String(commit?.body || "");
    if (!subject || isReleaseBotCommit(subject, body)) continue;

    const bullet = formatCommitBullet(subject, commit?.hash);
    const hasBreaking =
      /^[a-z]+(?:\([^)]+\))?!:/i.test(subject) ||
      /(?:^|\r?\n)BREAKING[- ]CHANGE:/i.test(body);

    if (hasBreaking) {
      sections.breaking.push(bullet);
      upgradeBump("major");
      continue;
    }

    if (/^feat(?:\([^)]+\))?:/i.test(subject)) {
      sections.added.push(bullet);
      upgradeBump("minor");
      continue;
    }

    if (/^fix(?:\([^)]+\))?:/i.test(subject)) {
      sections.fixed.push(bullet);
      upgradeBump("patch");
      continue;
    }

    if (/^perf(?:\([^)]+\))?:/i.test(subject)) {
      sections.performance.push(bullet);
      upgradeBump("patch");
      continue;
    }

    sections.changed.push(bullet);
    upgradeBump("patch");
  }

  return { bump, sections };
}

/**
 * Render a Keep-a-Changelog markdown entry for a single version.
 * @param {string} version
 * @param {string} dateStr
 * @param {{ breaking: string[]; added: string[]; fixed: string[]; performance: string[]; changed: string[] }} sections
 * @returns {string}
 */
export function buildChangelogEntry(version, dateStr, sections) {
  const blocks = [`## [${version}] - ${dateStr}`];
  const groups = [
    ["Breaking Changes", sections?.breaking || []],
    ["Added", sections?.added || []],
    ["Fixed", sections?.fixed || []],
    ["Performance", sections?.performance || []],
    ["Changed", sections?.changed || []],
  ];

  let hasItems = false;
  for (const [heading, items] of groups) {
    if (!items.length) continue;
    hasItems = true;
    blocks.push("", `### ${heading}`, "", ...items);
  }

  if (!hasItems) {
    blocks.push("", "### Changed", "", `- Maintenance release v${version}.`);
  }

  return `${blocks.join("\n")}\n`;
}

/**
 * Insert or stamp a version section in CHANGELOG.md and extract release notes.
 * If `## [version]` already exists (e.g. `Unreleased`), preserves curated notes and replaces the date.
 * @param {string} existingContent
 * @param {string} version
 * @param {string} dateStr
 * @param {string} generatedEntry
 * @returns {{ content: string; releaseNotes: string }}
 */
export function upsertChangelog(existingContent, version, dateStr, generatedEntry) {
  const eol = existingContent.includes("\r\n") ? "\r\n" : "\n";
  const normalized = existingContent.replace(/\r\n/g, "\n");
  const lines = normalized.split("\n");
  const escaped = version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const targetHeadingRe = new RegExp(`^##\\s+\\[${escaped}\\](?:\\s+-\\s+.*)?$`);

  const existingIdx = lines.findIndex((line) => targetHeadingRe.test(line));
  if (existingIdx !== -1) {
    lines[existingIdx] = `## [${version}] - ${dateStr}`;
    let nextSectionIdx = lines.length;
    for (let i = existingIdx + 1; i < lines.length; i++) {
      if (/^##\s+\[/.test(lines[i])) {
        nextSectionIdx = i;
        break;
      }
    }
    const releaseNotes = lines
      .slice(existingIdx + 1, nextSectionIdx)
      .join("\n")
      .trim();
    const out = lines.join("\n").replace(/\n/g, eol);
    return { content: out, releaseNotes };
  }

  const entryNorm = generatedEntry.replace(/\r\n/g, "\n").trimEnd();
  const entryLines = entryNorm.split("\n");
  const releaseNotes = entryLines.slice(1).join("\n").trim();

  const firstHeadingIdx = lines.findIndex((line) => /^##\s+\[/.test(line));
  let mergedLines;
  if (firstHeadingIdx !== -1) {
    mergedLines = [
      ...lines.slice(0, firstHeadingIdx),
      ...entryLines,
      "",
      ...lines.slice(firstHeadingIdx),
    ];
  } else {
    const trimmedEnd = normalized.trimEnd();
    mergedLines = trimmedEnd
      ? [...trimmedEnd.split("\n"), "", ...entryLines, ""]
      : ["# Changelog", "", ...entryLines, ""];
  }

  const out = mergedLines.join("\n").replace(/\n/g, eol);
  return { content: out, releaseNotes };
}

/**
 * Update the top-level `"version"` string in package.json or tauri.conf.json.
 * @param {string} content
 * @param {string} nextVersion
 * @returns {string}
 */
export function updateJsonVersion(content, nextVersion) {
  const re = /^(\s*"version"\s*:\s*)"[^"]*"/m;
  if (!re.test(content)) {
    throw new Error('Could not find top-level "version" field in JSON content');
  }
  return content.replace(re, `$1"${nextVersion}"`);
}

/**
 * Update `version = "..."` strictly inside `[workspace.package]` of root workspace Cargo.toml.
 * @param {string} content
 * @param {string} nextVersion
 * @returns {string}
 */
export function updateWorkspaceCargoTomlVersion(content, nextVersion) {
  const eol = content.includes("\r\n") ? "\r\n" : "\n";
  const lines = content.replace(/\r\n/g, "\n").split("\n");
  let inWorkspacePkg = false;
  let updated = false;

  for (let i = 0; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (/^\[/.test(trimmed)) {
      inWorkspacePkg = trimmed === "[workspace.package]";
      continue;
    }
    if (inWorkspacePkg && /^version\s*=\s*"[^"]*"/.test(trimmed)) {
      lines[i] = lines[i].replace(/^(version\s*=\s*)"[^"]*"/, `$1"${nextVersion}"`);
      updated = true;
      break;
    }
  }

  if (!updated) {
    throw new Error("Could not find version inside [workspace.package] in Cargo.toml");
  }
  return lines.join(eol);
}

/**
 * Extract `version = "..."` from `[workspace.package]` of workspace Cargo.toml.
 * @param {string} content
 * @returns {string}
 */
export function readWorkspaceCargoVersion(content) {
  const lines = content.replace(/\r\n/g, "\n").split("\n");
  let inWorkspacePkg = false;
  for (const line of lines) {
    const trimmed = line.trim();
    if (/^\[/.test(trimmed)) {
      inWorkspacePkg = trimmed === "[workspace.package]";
      continue;
    }
    const match = inWorkspacePkg && /^version\s*=\s*"([^"]*)"/.exec(trimmed);
    if (match) {
      return match[1];
    }
  }
  throw new Error("Could not find version inside [workspace.package] in Cargo.toml");
}

/**
 * Update `version = "..."` strictly inside the `[package]` section of Cargo.toml.
 * @param {string} content
 * @param {string} nextVersion
 * @returns {string}
 */
export function updateCargoTomlVersion(content, nextVersion) {
  const eol = content.includes("\r\n") ? "\r\n" : "\n";
  const lines = content.replace(/\r\n/g, "\n").split("\n");
  let inPackage = false;
  let updated = false;

  for (let i = 0; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (/^\[/.test(trimmed)) {
      inPackage = trimmed === "[package]";
      continue;
    }
    if (inPackage && /^version\s*=\s*"[^"]*"/.test(trimmed)) {
      lines[i] = lines[i].replace(/^(version\s*=\s*)"[^"]*"/, `$1"${nextVersion}"`);
      updated = true;
      break;
    }
  }

  if (!updated) {
    throw new Error("Could not find version inside [package] in Cargo.toml");
  }
  return lines.join(eol);
}

/**
 * Update `version = "..."` strictly inside the matching `[[package]]` block of Cargo.lock.
 * @param {string} content
 * @param {string} packageName
 * @param {string} nextVersion
 * @returns {string}
 */
export function updateCargoLockVersion(content, packageName, nextVersion) {
  const eol = content.includes("\r\n") ? "\r\n" : "\n";
  const lines = content.replace(/\r\n/g, "\n").split("\n");
  let inBlock = false;
  let matchedPackage = false;
  let updated = false;

  for (let i = 0; i < lines.length; i++) {
    const trimmed = lines[i].trim();
    if (trimmed === "[[package]]") {
      inBlock = true;
      matchedPackage = false;
      continue;
    }
    if (trimmed.startsWith("[") && trimmed !== "[[package]]") {
      inBlock = false;
      matchedPackage = false;
      continue;
    }
    if (inBlock && trimmed === `name = "${packageName}"`) {
      matchedPackage = true;
      continue;
    }
    if (inBlock && matchedPackage && /^version\s*=\s*"[^"]*"/.test(trimmed)) {
      lines[i] = lines[i].replace(/^(version\s*=\s*)"[^"]*"/, `$1"${nextVersion}"`);
      updated = true;
      break;
    }
  }

  if (!updated) {
    throw new Error(`Could not find package "${packageName}" version in Cargo.lock`);
  }
  return lines.join(eol);
}

function runGit(cwd, args, allowFailure = false) {
  try {
    return execFileSync("git", args, {
      cwd,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
    }).trim();
  } catch (err) {
    if (allowFailure) return null;
    throw err;
  }
}

function parseArgs(argv) {
  const opts = {
    bump: "auto",
    dryRun: false,
    tag: "",
    outputJson: "",
    notesOut: "",
    date: new Date().toISOString().slice(0, 10),
    rootDir: process.cwd(),
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--dry-run") {
      opts.dryRun = true;
    } else if (arg === "--bump" && argv[i + 1]) {
      opts.bump = argv[++i];
    } else if (arg === "--tag" && argv[i + 1]) {
      opts.tag = argv[++i];
    } else if (arg === "--output-json" && argv[i + 1]) {
      opts.outputJson = argv[++i];
    } else if (arg === "--notes-out" && argv[i + 1]) {
      opts.notesOut = argv[++i];
    } else if (arg === "--date" && argv[i + 1]) {
      opts.date = argv[++i];
    } else if (arg === "--root" && argv[i + 1]) {
      opts.rootDir = path.resolve(argv[++i]);
    }
  }

  return opts;
}

export function runReleaseBump(opts) {
  const rootDir = opts.rootDir || process.cwd();
  const pkgPath = path.join(rootDir, "package.json");
  const rootCargoTomlPath = path.join(rootDir, "Cargo.toml");
  const tauriConfPath = path.join(rootDir, "src-tauri", "tauri.conf.json");
  const cargoTomlPath = path.join(rootDir, "src-tauri", "Cargo.toml");
  const tauriCargoLockPath = path.join(rootDir, "src-tauri", "Cargo.lock");
  const rootCargoLockPath = path.join(rootDir, "Cargo.lock");
  const changelogPath = path.join(rootDir, "CHANGELOG.md");

  const hasPkgJson = fs.existsSync(pkgPath);
  const pkgContent = hasPkgJson ? fs.readFileSync(pkgPath, "utf8") : "";
  const rootCargoContent = fs.existsSync(rootCargoTomlPath)
    ? fs.readFileSync(rootCargoTomlPath, "utf8")
    : "";
  const currentVersion = hasPkgJson
    ? JSON.parse(pkgContent).version
    : readWorkspaceCargoVersion(rootCargoContent);
  parseSemver(currentVersion);

  const rawTags = runGit(rootDir, ["tag", "-l", "v*", "--sort=-v:refname"], true) || "";
  const validTags = rawTags
    .split(/\r?\n/)
    .map((t) => t.trim())
    .filter((t) => /^v\d+\.\d+\.\d+$/.test(t));
  const latestTag = validTags[0] || null;

  const currentTag = `v${currentVersion}`;
  const currentTagExists =
    runGit(rootDir, ["rev-parse", "-q", "--verify", `refs/tags/${currentTag}`], true) !== null;

  const headSubject = runGit(rootDir, ["log", "-1", "--pretty=%s"], true) || "";
  const headBody = runGit(rootDir, ["log", "-1", "--pretty=%b"], true) || "";

  if (opts.bump === "auto" && currentTagExists && isReleaseBotCommit(headSubject, headBody)) {
    return {
      shouldRelease: false,
      reason: "HEAD is already a release commit",
      currentVersion,
      nextVersion: currentVersion,
      tag: currentTag,
      bumpType: "none",
      releaseNotes: "",
    };
  }

  let explicitTagVersion = null;
  let logBaseTag = latestTag;
  if (opts.bump === "tag") {
    const explicitTag = String(opts.tag || currentTag).trim();
    if (!/^v\d+\.\d+\.\d+$/.test(explicitTag)) {
      throw new Error(`Invalid release tag: "${explicitTag}"`);
    }
    const tagVersion = explicitTag.replace(/^v/i, "");
    if (tagVersion !== currentVersion) {
      throw new Error(`Tag "${explicitTag}" does not match workspace version "${currentVersion}"`);
    }
    explicitTagVersion = tagVersion;
    logBaseTag = validTags.find((t) => t !== explicitTag) || null;
  }

  const logArgs = logBaseTag
    ? ["log", `${logBaseTag}..HEAD`, "--pretty=format:%H%x1f%s%x1f%b%x1e"]
    : ["log", "-n", "50", "--pretty=format:%H%x1f%s%x1f%b%x1e"];
  const rawLog = runGit(rootDir, logArgs, true) || "";
  const commits = rawLog
    .split("\x1e")
    .map((entry) => entry.trim())
    .filter(Boolean)
    .map((entry) => {
      const [hash = "", subject = "", body = ""] = entry.split("\x1f");
      return { hash: hash.trim(), subject: subject.trim(), body: body.trim() };
    });

  const classification = classifyCommits(commits);

  let baseVersion = currentVersion;
  if (latestTag) {
    const latestVer = latestTag.replace(/^v/i, "");
    if (compareSemver(latestVer, baseVersion) > 0) {
      baseVersion = latestVer;
    }
  }

  let bumpType = "none";
  let nextVersion = currentVersion;
  let shouldRelease = false;

  if (opts.bump === "tag") {
    bumpType = "tag";
    nextVersion = explicitTagVersion;
    shouldRelease = true;
  } else if (!currentTagExists && (opts.bump === "auto" || opts.bump === "initial" || opts.bump === "none")) {
    bumpType = "initial";
    nextVersion = currentVersion;
    shouldRelease = true;
  } else if (opts.bump === "major" || opts.bump === "minor" || opts.bump === "patch") {
    bumpType = opts.bump;
    nextVersion = bumpSemver(baseVersion, opts.bump);
    shouldRelease = true;
  } else if (opts.bump === "auto") {
    if (!classification.bump) {
      return {
        shouldRelease: false,
        reason: "No releasable commits since last tag",
        currentVersion,
        nextVersion: currentVersion,
        tag: currentTag,
        bumpType: "none",
        releaseNotes: "",
      };
    }
    bumpType = classification.bump;
    nextVersion = bumpSemver(baseVersion, classification.bump);
    shouldRelease = true;
  } else {
    return {
      shouldRelease: false,
      reason: `No release requested for bump="${opts.bump}"`,
      currentVersion,
      nextVersion: currentVersion,
      tag: currentTag,
      bumpType: "none",
      releaseNotes: "",
    };
  }

  const tag = `v${nextVersion}`;
  const generatedEntry = buildChangelogEntry(nextVersion, opts.date, classification.sections);
  const existingChangelog = fs.existsSync(changelogPath)
    ? fs.readFileSync(changelogPath, "utf8")
    : "# Changelog\n\n";
  const { content: nextChangelog, releaseNotes } = upsertChangelog(
    existingChangelog,
    nextVersion,
    opts.date,
    generatedEntry,
  );

  if (opts.notesOut && shouldRelease) {
    fs.mkdirSync(path.dirname(path.resolve(opts.notesOut)), { recursive: true });
    fs.writeFileSync(opts.notesOut, `${releaseNotes}\n`, "utf8");
  }

  if (!opts.dryRun && shouldRelease && opts.bump !== "tag") {
    if (hasPkgJson) {
      fs.writeFileSync(pkgPath, updateJsonVersion(pkgContent, nextVersion), "utf8");
    }

    if (fs.existsSync(rootCargoTomlPath) && rootCargoContent.includes("[workspace.package]")) {
      fs.writeFileSync(
        rootCargoTomlPath,
        updateWorkspaceCargoTomlVersion(rootCargoContent, nextVersion),
        "utf8",
      );
    }

    if (fs.existsSync(tauriConfPath)) {
      const conf = fs.readFileSync(tauriConfPath, "utf8");
      fs.writeFileSync(tauriConfPath, updateJsonVersion(conf, nextVersion), "utf8");
    }
    if (fs.existsSync(cargoTomlPath)) {
      const cargo = fs.readFileSync(cargoTomlPath, "utf8");
      fs.writeFileSync(cargoTomlPath, updateCargoTomlVersion(cargo, nextVersion), "utf8");
    }
    if (fs.existsSync(tauriCargoLockPath)) {
      const lock = fs.readFileSync(tauriCargoLockPath, "utf8");
      fs.writeFileSync(
        tauriCargoLockPath,
        updateCargoLockVersion(lock, "orca-enterprise", nextVersion),
        "utf8",
      );
    }
    if (fs.existsSync(rootCargoLockPath)) {
      let rootLock = fs.readFileSync(rootCargoLockPath, "utf8");
      for (const pkgName of ["orca-core", "orca-app", "orca-enterprise"]) {
        if (rootLock.includes(`name = "${pkgName}"`)) {
          rootLock = updateCargoLockVersion(rootLock, pkgName, nextVersion);
        }
      }
      fs.writeFileSync(rootCargoLockPath, rootLock, "utf8");
    }
    fs.writeFileSync(changelogPath, nextChangelog, "utf8");
  }

  return {
    shouldRelease,
    currentVersion,
    nextVersion,
    tag,
    bumpType,
    latestTag,
    commitCount: commits.length,
    releaseNotes,
  };
}

const isDirectEntry =
  Boolean(import.meta.main) ||
  Boolean(process.argv[1] && pathToFileURL(path.resolve(process.argv[1])).href === import.meta.url);

if (isDirectEntry) {
  const opts = parseArgs(process.argv.slice(2));
  const result = runReleaseBump(opts);
  if (opts.outputJson) {
    fs.mkdirSync(path.dirname(path.resolve(opts.outputJson)), { recursive: true });
    fs.writeFileSync(opts.outputJson, `${JSON.stringify(result, null, 2)}\n`, "utf8");
  }
  console.log(JSON.stringify(result, null, 2));
}
