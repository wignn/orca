import { expect, test } from 'bun:test';
import { calendarPayload, economicEventPhase, economicEventTime, eventImpact, eventTimeLabel, eventValue, groupEconomicEvents } from '../src/lib/economic-events';

const now = Date.parse('2026-11-29T12:00:00Z');

test('calendar accepts supported envelopes and rejects malformed responses without inventing an empty success', () => {
  for (const response of [[], { events: [] }, { items: [] }, { data: { items: [] } }]) expect(calendarPayload(response).events).toHaveLength(0);
  for (const response of [null, {}, { data: {} }, { events: null }, { events: 'bad' }]) expect(() => calendarPayload(response)).toThrow('Invalid calendar response');
  const payload = calendarPayload({ data: { source: 'Provider', timezone: 'UTC', events: [null, [], { title: 'CPI', actual: 0, previous: '1.2%', country: 'US' }] } });
  expect(payload.source).toBe('Provider');
  expect(payload.timezone).toBe('UTC');
  expect(payload.events).toHaveLength(1);
  expect(payload.events[0].actual).toBe('0');
  expect(payload.events[0].previous).toBe('1.2%');
});

test('events never assume device-local time or midnight for missing schedules', () => {
  const event = { date: '2026-11-29', time: '13:00' };
  expect(economicEventTime(event)).toBeNull();
  expect(economicEventTime(event, 'America/New_York')).toBeNull();
  expect(economicEventTime({ date: '2026-11-29' }, 'UTC')).toBeNull();
  expect(economicEventTime({ ...event, time: 'Tentative' }, 'UTC')).toBeNull();
  expect(economicEventTime(event, 'UTC')).toBe(now + 3600_000);
  expect(economicEventTime({ ...event, timezone: '+01:00' })).toBe(now);
  expect(economicEventTime({ date: '2026-11-29T13:00:00+01:00' })).toBe(now);
  expect(economicEventTime({ timestamp: now })).toBe(now);
  expect(economicEventTime({ timestamp: now / 1000 })).toBe(now);
  expect(economicEventTime({ date: '2026-02-30T13:00:00Z' })).toBeNull();
  expect(economicEventTime({ timestamp: Infinity })).toBeNull();
  expect(eventTimeLabel(event)).toBe('Unverified');
});

test('actual values, not elapsed clocks, determine actual-reported status', () => {
  expect(economicEventPhase({ timestamp: now - 1 }, now)).toBe('Awaiting actual');
  expect(economicEventPhase({ timestamp: now }, now)).toBe('Awaiting actual');
  expect(economicEventPhase({ timestamp: now + 1 }, now)).toBe('Upcoming');
  expect(economicEventPhase({ actual: 0 }, now)).toBe('Actual reported');
  expect(economicEventPhase({ date: '2026-11-28' }, now)).toBe('Time unverified');
  expect(eventImpact({})).toBe('unknown');
  expect(eventImpact({ impact: ' Medium ' })).toBe('medium');
});

test('unknown metrics stay missing while zero, negative, percentage and text actuals remain usable', () => {
  for (const value of [null, undefined, '', ' ', NaN, Infinity, false, {}, 'N/A', 'pending', '-']) expect(eventValue(value)).toBe('—');
  for (const [value, expected] of [[0, '0'], [-1, '-1'], ['2.5%', '2.5%'], [' Unchanged ', 'Unchanged']] as const) expect(eventValue(value)).toBe(expected);
});

test('country and impact are independent exact filters and groups preserve honest status', () => {
  const events = [
    { title: 'Next', timestamp: now + 5000, country: 'US', impact: 'high' },
    { title: 'First', timestamp: now + 1000, country: 'US', impact: 'high' },
    { title: 'Past no result', timestamp: now - 1000, country: 'US' },
    { title: 'Reported', timestamp: now - 1000, actual: 0, country: 'Japan', impact: 'low' },
    { title: 'Unknown', country: 'US', impact: 'medium' },
  ];
  const groups = groupEconomicEvents(events, '', '', now);
  expect(groups.map((g) => g.phase)).toEqual(['Upcoming', 'Awaiting actual', 'Actual reported', 'Time unverified']);
  expect(groups[0].events.map((e) => e.title)).toEqual(['First', 'Next']);
  expect(groupEconomicEvents(events, 'US', 'high', now)[0].events).toHaveLength(2);
  expect(groupEconomicEvents(events, 'Japan', 'high', now)).toHaveLength(0);
  expect(groupEconomicEvents(events, 'USA', '', now)).toHaveLength(0);
  expect(groupEconomicEvents(events, '', 'unknown', now)[0].phase).toBe('Awaiting actual');
});
