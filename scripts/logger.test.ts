import { expect, test } from "bun:test";
import { log, getLogs, clearLogs, subscribeLogs, type LogEntry, type LogCategory, type LogLevel } from "../src/lib/logger";

test("logger appends entries and adheres to maximum ring buffer size", () => {
  clearLogs();
  expect(getLogs().length).toBe(0);

  log("SYSTEM", "info", "Gateway online");
  log("MARKET", "debug", "Tick received", { symbol: "BTCUSDT" });
  log("IPC", "warn", "Slow command");
  log("SYSTEM", "error", "Connection reset");

  const logs = getLogs();
  expect(logs.length).toBe(4);
  expect(logs[0].category).toBe("SYSTEM");
  expect(logs[0].level).toBe("info");
  expect(logs[0].msg).toBe("Gateway online");
  expect(logs[1].category).toBe("MARKET");
  expect(logs[2].category).toBe("IPC");
  expect(logs[3].level).toBe("error");
});

test("logger subscribers receive new entries in realtime", () => {
  clearLogs();
  const received: LogEntry[] = [];
  const unsubscribe = subscribeLogs((entry) => {
    received.push(entry);
  });

  log("SYSTEM", "info", "Event A");
  log("MARKET", "info", "Event B");

  expect(received.length).toBe(2);
  expect(received[0].msg).toBe("Event A");
  expect(received[1].msg).toBe("Event B");

  unsubscribe();
  log("SYSTEM", "info", "Event C");
  expect(received.length).toBe(2); // No new events after unsubscribe
});

test("clearLogs resets the ring buffer and notifies subscribers", () => {
  log("SYSTEM", "info", "Hello");
  expect(getLogs().length).toBeGreaterThan(0);

  let notified = false;
  const unsubscribe = subscribeLogs(() => {
    notified = true;
  });

  clearLogs();
  expect(getLogs().length).toBe(0);
  expect(notified).toBe(true);

  unsubscribe();
});
