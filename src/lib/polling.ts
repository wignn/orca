/** Skip hidden windows and never overlap a slow request with the next interval. */
export function createPollTask(run: () => Promise<unknown>, isVisible: () => boolean) {
  let running = false;
  let stopped = false;
  return {
    tick: async () => {
      if (stopped || running || !isVisible()) return;
      running = true;
      try { await run(); } catch { /* The data loader reports its own errors. */ }
      finally { running = false; }
    },
    stop: () => { stopped = true; },
  };
}

export function every(ms: number, run: () => Promise<unknown>, shouldRun?: () => boolean) {
  const task = createPollTask(run, () => !document.hidden && (shouldRun ? shouldRun() : true));
  const id = setInterval(() => { void task.tick(); }, ms);
  return () => { task.stop(); clearInterval(id); };
}
