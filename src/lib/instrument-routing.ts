/** Retired oil IDs resolve to the current broker instruments, not futures contracts. */
export function canonicalInstrument(symbol: string): string {
  const clean = symbol.trim().toUpperCase();
  return ({ USOIL: 'XTIUSD', WTI: 'XTIUSD', XTI: 'XTIUSD', UKOIL: 'XBRUSD', BRENT: 'XBRUSD', NATGAS: 'NAT.GAS' } as Record<string, string>)[clean] ?? clean;
}

export const TRADINGVIEW_REFERENCES: Record<string, { providerSymbol: string; description: string }> = {
  XTIUSD: { providerSymbol: 'PEPPERSTONE:SPOTCRUDE', description: 'WTI spot CFD reference (different broker feed)' },
  XBRUSD: { providerSymbol: 'PEPPERSTONE:SPOTBRENT', description: 'Brent spot CFD reference (different broker feed)' },
  '20+ YEAR TREASURY BOND': { providerSymbol: 'NASDAQ:TLT', description: 'iShares 20+ Year Treasury Bond ETF reference' },
  'BUILD AMERICA BOND': { providerSymbol: 'AMEX:BAB', description: 'Invesco taxable municipal bond ETF reference' },
  'SENIOR LOAN': { providerSymbol: 'AMEX:BKLN', description: 'Invesco Senior Loan ETF reference' },
  US10Y: { providerSymbol: 'TVC:US10Y', description: 'US 10-Year Treasury yield (%)' },
};

export function tradingViewReference(symbol: string) {
  return TRADINGVIEW_REFERENCES[canonicalInstrument(symbol)] ?? null;
}
