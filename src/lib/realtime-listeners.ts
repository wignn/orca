// Install both native event listeners before starting/re-attaching the stream.
export function attachRealtime(
  listeners: Array<Promise<() => void>>,
  start: () => Promise<unknown>,
  onError: (error: unknown) => void,
): () => void {
  let disposed = false;
  const cleanups: Array<() => void> = [];
  const ready = listeners.map(async (listener) => {
    const cleanup = await listener;
    if (disposed) cleanup();
    else cleanups.push(cleanup);
  });
  void Promise.all(ready).then(async () => {
    if (!disposed) await start();
  }).catch((error) => {
    if (!disposed) onError(error);
    disposed = true;
    cleanups.splice(0).forEach((cleanup) => cleanup());
  });
  return () => {
    disposed = true;
    cleanups.splice(0).forEach((cleanup) => cleanup());
  };
}
