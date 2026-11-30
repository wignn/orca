type ArticleContext = { title?: string; summary?: string; symbols?: unknown };

const aliases: Record<string, string[]> = {
  BTC: ['bitcoin'], ETH: ['ethereum', 'ether'], SOL: ['solana'],
  XAU: ['gold', 'bullion'], XAG: ['silver'],
  EUR: ['euro'], GBP: ['sterling', 'british pound'], JPY: ['yen'],
};

/** Text relevance only, not a provider-certified instrument tag or causal signal. */
export function newsMatchesSymbol(article: ArticleContext, symbol: string | null): boolean {
  if (!symbol) return false;
  const exact = symbol.trim().toUpperCase();
  if (Array.isArray(article.symbols) && article.symbols.some((tag) => typeof tag === 'string' && tag.toUpperCase() === exact)) return true;
  const pair = exact.replace(/_(SPOT|PERP)$/, '');
  const terms = [exact, pair];
  for (const [asset, names] of Object.entries(aliases)) {
    if (pair === asset || pair === `${asset}USD` || pair === `${asset}USDT`) terms.push(asset, ...names);
  }
  const text = `${article.title ?? ''} ${article.summary ?? ''}`;
  return terms.some((term) => {
    const escaped = term.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return new RegExp(`(^|[^a-z0-9])${escaped}(?=$|[^a-z0-9])`, 'i').test(text);
  });
}
