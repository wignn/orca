/**
 * Institutional Terminal Log Stream
 * High-throughput, bounded ring-buffer capturing application, WebSocket, IPC, and market events.
 */

export type LogLevel = "info" | "warn" | "error" | "debug";
export type LogCategory = "SYSTEM" | "MARKET" | "IPC" | "AUDIO" | "AUTH";

export interface LogEntry {
  id: number;
  ts: number; // UTC millisecond timestamp
  category: LogCategory;
  level: LogLevel;
  msg: string;
  data?: unknown;
}

const MAX_LOG_ENTRIES = 1000;
let nextId = 1;
const logBuffer: LogEntry[] = [];
const subscribers = new Set<(entry: LogEntry | null) => void>();

export function log(category: LogCategory, level: LogLevel, msg: string, data?: unknown): void {
  const entry: LogEntry = {
    id: nextId++,
    ts: Date.now(),
    category,
    level,
    msg,
    data,
  };

  logBuffer.push(entry);
  if (logBuffer.length > MAX_LOG_ENTRIES) {
    logBuffer.splice(0, logBuffer.length - MAX_LOG_ENTRIES);
  }

  subscribers.forEach((fn) => {
    try {
      fn(entry);
    } catch (e) {
      console.error("[Logger] Listener error:", e);
    }
  });
}

export function getLogs(): LogEntry[] {
  return [...logBuffer];
}

export function clearLogs(): void {
  logBuffer.length = 0;
  subscribers.forEach((fn) => {
    try {
      fn(null);
    } catch (e) {
      console.error("[Logger] Listener error:", e);
    }
  });
}

export function subscribeLogs(fn: (entry: LogEntry | null) => void): () => void {
  subscribers.add(fn);
  return () => {
    subscribers.delete(fn);
  };
}

// Log initial terminal boot event
if (typeof window !== "undefined") {
  log("SYSTEM", "info", "ORCA Enterprise Institutional Terminal initialized");
}
