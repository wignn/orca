/** Refresh recency on read when present in the bounded map. */
export function lruGet<K, V>(map: Map<K, V>, key: K): V | undefined {
  const value = map.get(key);
  if (value !== undefined || map.has(key)) {
    map.delete(key);
    map.set(key, value as V);
  }
  return value;
}

/** Insert or refresh a key in insertion order and evict the oldest entries above `maxSize`. */
export function lruSet<K, V>(map: Map<K, V>, key: K, value: V, maxSize: number): void {
  if (maxSize <= 0) {
    map.clear();
    return;
  }
  if (map.has(key)) {
    map.delete(key);
  }
  map.set(key, value);
  while (map.size > maxSize) {
    const oldest = map.keys().next();
    if (oldest.done) break;
    map.delete(oldest.value);
  }
}
