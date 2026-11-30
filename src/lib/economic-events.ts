export type EconomicEventRow = {
  id?: string; title?: string; event?: string; country?: string; currency?: string;
  date?: string; time?: string; timestamp?: number | string; timezone?: string;
  actual?: string | number | null; forecast?: string | number | null;
  previous?: string | number | null; impact?: string; source?: string;
};

export function eventValue(value: unknown): string {
  if (typeof value === 'number') return Number.isFinite(value) ? String(value) : '—';
  if (typeof value !== 'string') return '—';
  const text = value.trim();
  return !text || /^(?:—|-|n\/?a|null|pending)$/i.test(text) ? '—' : text;
}

function text(value: unknown): string | undefined {
  return typeof value === 'string' && value.trim() ? value.trim() : undefined;
}

export function calendarPayload(response: unknown): { events: EconomicEventRow[]; source?: string; timezone?: string } {
  const outer = response && typeof response === 'object' ? response as Record<string, unknown> : {};
  const payload = outer.data ?? response;
  const obj = payload && typeof payload === 'object' ? payload as Record<string, unknown> : {};
  const rows = Array.isArray(payload) ? payload : obj.events ?? obj.items;
  if (!Array.isArray(rows)) throw new Error('Invalid calendar response');
  return {
    events: rows.filter((row): row is EconomicEventRow => Boolean(row && typeof row === 'object' && !Array.isArray(row)))
      .map((row) => ({
        id: text(row.id), title: text(row.title), event: text(row.event), country: text(row.country),
        currency: text(row.currency), date: text(row.date), time: text(row.time), timezone: text(row.timezone),
        timestamp: typeof row.timestamp === 'number' || typeof row.timestamp === 'string' ? row.timestamp : undefined,
        actual: eventValue(row.actual), forecast: eventValue(row.forecast), previous: eventValue(row.previous),
        impact: text(row.impact), source: text(row.source),
      })),
    source: text(obj.source) ?? text(outer.source), timezone: text(obj.timezone) ?? text(outer.timezone),
  };
}

export function economicEventTime(event: EconomicEventRow, timezone?: string): number | null {
  if (typeof event.timestamp === 'number') {
    const n = event.timestamp < 1e12 ? event.timestamp * 1000 : event.timestamp;
    return n > 0 && n <= 8.64e15 && Number.isFinite(n) ? n : null;
  }
  const raw = typeof event.timestamp === 'string' ? event.timestamp :
    event.date?.includes('T') ? event.date : event.date && event.time ? `${event.date}T${event.time}` : '';
  if (!raw) return null;
  const zone = event.timezone ?? timezone;
  const offset = zone && /^(?:UTC|GMT|Z)$/i.test(zone) ? 'Z' : zone && /^[+-]\d{2}:\d{2}$/.test(zone) ? zone : '';
  const value = /(?:Z|[+-]\d{2}:?\d{2})$/i.test(raw) ? raw : offset ? `${raw}${offset}` : '';
  // Do not let Date.parse silently treat an unspecified timezone as device-local.
  if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}(?::\d{2}(?:\.\d{1,3})?)?(?:Z|[+-]\d{2}:?\d{2})$/i.test(value)) return null;
  const millis = Date.parse(value);
  // Reject normalized impossible dates, such as February 30.
  const date = raw.slice(0, 10);
  const check = new Date(`${date}T00:00:00Z`);
  return Number.isFinite(millis) && Number.isFinite(check.getTime()) && check.toISOString().slice(0, 10) === date ? millis : null;
}

export type EventPhase = 'Upcoming' | 'Actual reported' | 'Awaiting actual' | 'Time unverified';
export function economicEventPhase(event: EconomicEventRow, now: number, timezone?: string): EventPhase {
  if (eventValue(event.actual) !== '—') return 'Actual reported';
  const time = economicEventTime(event, timezone);
  return time === null ? 'Time unverified' : time > now ? 'Upcoming' : 'Awaiting actual';
}

export function eventImpact(event: EconomicEventRow): string {
  const value = event.impact?.trim().toLowerCase();
  return value === 'high' || value === 'medium' || value === 'low' ? value : 'unknown';
}

export function groupEconomicEvents(events: EconomicEventRow[], country: string, impact: string, now: number, timezone?: string) {
  const filtered = events.filter((event) => (!country || event.country === country) && (!impact || eventImpact(event) === impact));
  const phases: EventPhase[] = ['Upcoming', 'Awaiting actual', 'Actual reported', 'Time unverified'];
  return phases.map((phase) => ({ phase, events: filtered.filter((event) => economicEventPhase(event, now, timezone) === phase)
    .sort((a, b) => {
      const x = economicEventTime(a, timezone), y = economicEventTime(b, timezone);
      if (x === null) return y === null ? 0 : 1;
      if (y === null) return -1;
      return phase === 'Actual reported' ? y - x : x - y;
    }) })).filter((group) => group.events.length);
}

export function eventTimeLabel(event: EconomicEventRow, timezone?: string): string {
  const time = economicEventTime(event, timezone);
  return time === null ? 'Unverified' : new Date(time).toLocaleString('en-GB', {
    timeZone: 'UTC', day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit', hourCycle: 'h23',
  });
}
