import { expect, test } from 'bun:test';
import { attachRealtime } from '../src/lib/realtime-listeners';

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

test('stream starts only after both listeners are installed', async () => {
  let status!: (cleanup: () => void) => void;
  let events!: (cleanup: () => void) => void;
  let starts = 0;
  let closed = 0;
  const detach = attachRealtime([
    new Promise((resolve) => { status = resolve; }),
    new Promise((resolve) => { events = resolve; }),
  ], async () => { starts++; }, () => { throw new Error('unexpected'); });
  status(() => { closed++; });
  await settle();
  expect(starts).toBe(0);
  events(() => { closed++; });
  await settle();
  expect(starts).toBe(1);
  detach();
  detach();
  expect(closed).toBe(2);
});

test('unmount before listener setup cleans late registrations and does not start stream', async () => {
  let resolve!: (cleanup: () => void) => void;
  let starts = 0;
  let closed = 0;
  const detach = attachRealtime([new Promise((ready) => { resolve = ready; })],
    async () => { starts++; }, () => {});
  detach();
  resolve(() => { closed++; });
  await settle();
  expect(starts).toBe(0);
  expect(closed).toBe(1);
});

test('registration or startup failures report errors and clean installed listeners', async () => {
  for (const registrationFails of [true, false]) {
    let closed = 0;
    const errors: unknown[] = [];
    attachRealtime([
      Promise.resolve(() => { closed++; }),
      registrationFails ? Promise.reject('registration') : Promise.resolve(() => { closed++; }),
    ], async () => { throw 'startup'; }, (error) => { errors.push(error); });
    await settle();
    expect(errors).toEqual([registrationFails ? 'registration' : 'startup']);
    expect(closed).toBe(registrationFails ? 1 : 2);
  }
});
