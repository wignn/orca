import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const DEFAULT_REPO = "wignn/orca-enterprise-releases";

function normalizeVersion(raw) {
  const clean = String(raw || "").trim().replace(/^v/i, "");
  if (!/^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(clean)) {
    throw new Error(`Invalid semantic version: "${raw}"`);
  }
  return clean;
}

function normalizeTag(rawTag, cleanVersion) {
  const trimmed = String(rawTag || "").trim();
  return trimmed || `v${cleanVersion}`;
}

function normalizeRepo(rawRepo) {
  const trimmed = String(rawRepo || "").trim().replace(/^\/+|\/+$/g, "");
  if (!trimmed || !/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(trimmed)) {
    throw new Error(`Invalid GitHub repository identifier: "${rawRepo}"`);
  }
  return trimmed;
}

function buildDownloadUrl(repo, tag, assetName) {
  const cleanAsset = String(assetName || "").trim();
  if (!cleanAsset || cleanAsset.includes("/") || cleanAsset.includes("\\") || /\s/.test(cleanAsset)) {
    throw new Error(`Invalid release asset filename: "${assetName}"`);
  }
  return `https://github.com/${repo}/releases/download/${tag}/${cleanAsset}`;
}

/**
 * Build an ORCA Enterprise / Tauri-compatible `latest.json` updater manifest.
 * @param {{
 *   version: string;
 *   tag?: string;
 *   repo?: string;
 *   notes?: string;
 *   pubDate?: string;
 *   platforms: Array<{ key: string; assetName: string; signature: string }>;
 * }} input
 */
export function buildReleaseManifest(input) {
  const version = normalizeVersion(input?.version);
  const tag = normalizeTag(input?.tag, version);
  const repo = normalizeRepo(input?.repo || DEFAULT_REPO);
  const notes = String(input?.notes ?? "").trim();
  const pubDate = input?.pubDate ? String(input.pubDate).trim() : new Date().toISOString();

  if (!Array.isArray(input?.platforms) || input.platforms.length === 0) {
    throw new Error("At least one platform artifact entry is required");
  }

  /** @type {Record<string, { signature: string; url: string }>} */
  const platforms = {};
  for (const item of input.platforms) {
    const key = String(item?.key || "").trim();
    if (!key) {
      throw new Error("Platform key cannot be empty");
    }
    const signature = String(item?.signature || "").trim();
    if (!signature) {
      throw new Error(`Missing minisign signature for platform "${key}"`);
    }
    const url = buildDownloadUrl(repo, tag, item?.assetName);
    platforms[key] = { signature, url };
  }

  return {
    version,
    notes,
    pub_date: pubDate,
    platforms,
  };
}

function parsePlatformSpec(rawSpec) {
  const spec = String(rawSpec || "").trim();
  const eqIdx = spec.indexOf("=");
  if (eqIdx <= 0) {
    throw new Error(`Invalid --platform spec "${spec}"; expected <key>=<asset-filename>:<sig-path>`);
  }
  const key = spec.slice(0, eqIdx).trim();
  const rest = spec.slice(eqIdx + 1).trim();
  // Asset filename has no ':', whereas Windows signature paths after ':' can contain drive letters (C:\...).
  const colonIdx = rest.indexOf(":");
  if (colonIdx <= 0 || colonIdx >= rest.length - 1) {
    throw new Error(`Invalid --platform target "${rest}"; expected <asset-filename>:<sig-path>`);
  }
  const assetName = rest.slice(0, colonIdx).trim();
  const sigPath = rest.slice(colonIdx + 1).trim();
  return { key, assetName, sigPath };
}

function parseArgs(argv) {
  const opts = {
    version: "",
    tag: "",
    repo: DEFAULT_REPO,
    notesFile: "",
    pubDate: "",
    out: "latest.json",
    platformSpecs: /** @type {string[]} */ ([]),
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--version" && argv[i + 1]) {
      opts.version = argv[++i];
    } else if (arg === "--tag" && argv[i + 1]) {
      opts.tag = argv[++i];
    } else if (arg === "--repo" && argv[i + 1]) {
      opts.repo = argv[++i];
    } else if (arg === "--notes-file" && argv[i + 1]) {
      opts.notesFile = argv[++i];
    } else if (arg === "--pub-date" && argv[i + 1]) {
      opts.pubDate = argv[++i];
    } else if (arg === "--out" && argv[i + 1]) {
      opts.out = argv[++i];
    } else if (arg === "--platform" && argv[i + 1]) {
      opts.platformSpecs.push(argv[++i]);
    } else {
      throw new Error(`Unknown or incomplete argument: "${arg}"`);
    }
  }
  return opts;
}

const isDirectEntry =
  Boolean(import.meta.main) ||
  Boolean(process.argv[1] && pathToFileURL(path.resolve(process.argv[1])).href === import.meta.url);

if (isDirectEntry) {
  const opts = parseArgs(process.argv.slice(2));
  const notes = opts.notesFile ? fs.readFileSync(opts.notesFile, "utf8") : "";
  const platforms = opts.platformSpecs.map((spec) => {
    const { key, assetName, sigPath } = parsePlatformSpec(spec);
    const signature = fs.readFileSync(sigPath, "utf8").trim();
    return { key, assetName, signature };
  });

  const manifest = buildReleaseManifest({
    version: opts.version,
    tag: opts.tag,
    repo: opts.repo,
    notes,
    pubDate: opts.pubDate || undefined,
    platforms,
  });

  const outPath = path.resolve(opts.out);
  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, `${JSON.stringify(manifest, null, 2)}\n`, "utf8");
  console.log(`Generated release manifest v${manifest.version} at ${outPath}`);
}
