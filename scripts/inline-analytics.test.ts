import { expect, test } from 'bun:test';
import { queueAnalytics } from '../src/lib/private-analytics-dev';

test('inline requests serialize and skip a queued pair that is no longer on screen', async () => {
  const order: string[] = [];
  let release!: () => void;
  const first = queueAnalytics(async () => { order.push('scan'); await new Promise<void>((done) => { release = done; }); });
  const stale = queueAnalytics(async () => { order.push('stale'); }, () => false);
  const fresh = queueAnalytics(async () => { order.push('current'); return 0.42; });
  await Promise.resolve();
  expect(order).toEqual(['scan']);
  release();
  expect(await stale).toBeUndefined();
  expect(await fresh).toBe(0.42);
  await first;
  expect(order).toEqual(['scan', 'current']);
});

test('an unavailable request does not block the next panel', async () => {
  await expect(queueAnalytics(async () => { throw new Error('Unavailable'); })).rejects.toThrow('Unavailable');
  expect(await queueAnalytics(async () => 'ready')).toBe('ready');
});
