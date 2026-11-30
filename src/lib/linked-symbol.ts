/** Link exact provider IDs, never infer an alias between spot, perpetual or broker symbols. */
export interface SymbolPort {
  read: () => string | null;
  write: (symbol: string) => void;
  subscribe: (listener: () => void) => () => void;
}

export function linkSymbols(monitor: SymbolPort, alpha: SymbolPort, allowed: (symbol: string) => boolean): () => void {
  let syncing = false;
  let monitorSymbol = monitor.read();
  let alphaSymbol = alpha.read();
  const transfer = (from: SymbolPort, to: SymbolPort) => {
    const symbol = from.read();
    if (syncing || !symbol || !allowed(symbol) || symbol === to.read()) return;
    syncing = true;
    try {
      to.write(symbol);
    } finally {
      monitorSymbol = monitor.read();
      alphaSymbol = alpha.read();
      syncing = false;
    }
  };
  // Entering Alpha follows the current Monitor context, not its stale saved symbol.
  transfer(monitor, alpha);
  const stopMonitor = monitor.subscribe(() => {
    const symbol = monitor.read();
    if (symbol === monitorSymbol) return;
    monitorSymbol = symbol;
    transfer(monitor, alpha);
  });
  const stopAlpha = alpha.subscribe(() => {
    const symbol = alpha.read();
    if (symbol === alphaSymbol) return;
    alphaSymbol = symbol;
    transfer(alpha, monitor);
  });
  return () => { stopMonitor(); stopAlpha(); };
}
