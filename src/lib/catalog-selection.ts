/** A partial/refreshed catalog is not permission to replace a selected instrument. */
export function retainInstrumentSelection(current: string | null, catalog: ReadonlyArray<{ symbol: string }>): string | null {
  return current || catalog[0]?.symbol || null;
}
