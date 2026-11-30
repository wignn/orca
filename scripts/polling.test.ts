import { expect, test } from 'bun:test';
import { createPollTask } from '../src/lib/polling';

test('polling skips overlapping requests and resumes after completion', async () => {
  let calls = 0;
  let finish!: () => void;
  const task = createPollTask(() => { calls++; return new Promise<void>((resolve) => { finish = resolve; }); }, () => true);
  const first = task.tick();
  await task.tick();
  await task.tick();
  expect(calls).toBe(1);
  finish();
  await first;
  const next = task.tick();
  expect(calls).toBe(2);
  finish();
  await next;
});

test('hidden and stopped pollers issue no new requests', async () => {
  let visible = false;
  let calls = 0;
  const task = createPollTask(async () => { calls++; }, () => visible);
  await task.tick();
  expect(calls).toBe(0);
  visible = true;
  await task.tick();
  expect(calls).toBe(1);
  task.stop();
  await task.tick();
  expect(calls).toBe(1);
});

test('a failed request releases the polling slot', async () => {
  let calls = 0;
  const task = createPollTask(async () => { calls++; throw new Error('offline'); }, () => true);
  await task.tick();
  await task.tick();
  expect(calls).toBe(2);
});
