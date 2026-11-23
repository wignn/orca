import { getState } from "./store";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: any;
  }
}

export async function invokeNativeHttp<T = any>(
  url: string,
  method = "GET",
  headers: Record<string, string> = {},
  body?: string
): Promise<T> {
  if (typeof window !== "undefined" && window.__TAURI_INTERNALS__) {
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const res: { status: number; headers: Record<string, string>; body: string } = await invoke(
        "native_http_request",
        {
          req: {
            url,
            method,
            headers,
            body: body || null,
          },
        }
      );
      if (res.status >= 400) {
        throw new Error(`HTTP ${res.status}: ${res.body}`);
      }
      try {
        return JSON.parse(res.body) as T;
      } catch {
        return res.body as unknown as T;
      }
    } catch (err: any) {
      console.warn("Tauri native HTTP failed, falling back to fetch:", err);
    }
  }

  const r = await fetch(url, {
    method,
    headers: {
      "Content-Type": "application/json",
      ...headers,
    },
    body: body || undefined,
  });

  if (!r.ok) {
    const txt = await r.text().catch(() => "");
    throw new Error(`HTTP ${r.status}: ${txt || r.statusText}`);
  }
  return r.headers.get("content-type")?.includes("json") ? r.json() : (r.text() as unknown as T);
}

export async function api<T = any>(path: string, opts?: RequestInit): Promise<T> {
  const { credentials } = getState();
  const base = credentials.baseUrl.replace(/\/+$/, "");
  const url = path.startsWith("http") ? path : `${base}${path.startsWith("/") ? "" : "/"}${path}`;

  const headers: Record<string, string> = {};
  if (credentials.jwtToken) {
    headers["Authorization"] = `Bearer ${credentials.jwtToken}`;
  } else if (credentials.apiKey) {
    headers["X-API-Key"] = credentials.apiKey;
  }

  if (opts?.headers) {
    Object.assign(headers, opts.headers);
  }

  const method = opts?.method || "GET";
  const body = typeof opts?.body === "string" ? opts.body : undefined;

  return invokeNativeHttp<T>(url, method, headers, body);
}

export const post = <T = any>(path: string, body?: unknown) =>
  api<T>(path, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body || {}),
  });
