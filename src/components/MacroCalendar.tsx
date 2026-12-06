import { useEffect, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { calendarPayload, economicEventTime, eventImpact, eventTimeLabel, eventValue, groupEconomicEvents, type EconomicEventRow } from '../lib/economic-events';
import './economic-events.css';

type CalendarSnapshot = { events: EconomicEventRow[]; source?: string; timezone?: string; receivedAt: number };

export function MacroCalendarPanel({ active = true }: { active?: boolean }) {
  const [snapshot, setSnapshot] = useState<CalendarSnapshot>();
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [country, setCountry] = useState('');
  const [impact, setImpact] = useState('');
  const [now, setNow] = useState(Date.now());
  const refresh = useRef<() => void>(() => {});

  useEffect(() => {
    let activePoll = true;
    let inFlight = false;
    const fetchEvents = async () => {
      if (inFlight) return;
      inFlight = true;
      setLoading(true);
      try {
        const payload = calendarPayload(await invoke('pia_get_calendar'));
        if (activePoll) {
          setSnapshot({ ...payload, receivedAt: Date.now() });
          setError(null);
        }
      } catch (reason) {
        if (activePoll) setError(reason instanceof Error ? reason.message : String(reason));
      } finally {
        inFlight = false;
        if (activePoll) setLoading(false);
      }
    };
    refresh.current = () => { void fetchEvents(); };
    void fetchEvents();
    // Retain the existing five-minute calendar refresh, not another feed.
    const refreshTimer = setInterval(() => { if (!document.hidden) void fetchEvents(); }, 5 * 60_000);
    return () => { activePoll = false; refresh.current = () => {}; clearInterval(refreshTimer); };
  }, []);

  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const clock = setInterval(() => { if (!document.hidden) setNow(Date.now()); }, 30_000);
    return () => clearInterval(clock);
  }, [active]);

  const events = snapshot?.events ?? [];
  const countries = [...new Set(events.flatMap((event) => event.country ? [event.country] : []))].sort();
  const groups = groupEconomicEvents(events, country, impact, now, snapshot?.timezone);
  const visibleCount = groups.reduce((sum, group) => sum + group.events.length, 0);

  return <div className="macro-cal-container economic-events" aria-label="Economic Events">
    <div className="ph"><span className="code">ECON</span>Economic Events
      <button type="button" className="mini ph-r" aria-label="Refresh economic events" disabled={loading} onClick={() => refresh.current()}>{loading ? 'Loading' : 'Refresh'}</button>
    </div>
    <div className="econ-filters" role="group" aria-label="Economic event filters">
      <select aria-label="Event country" value={country} onChange={(e) => setCountry(e.target.value)}>
        <option value="">All countries</option>
        {country && !countries.includes(country) && <option value={country}>{country} (not loaded)</option>}
        {countries.map((value) => <option key={value} value={value}>{value}</option>)}
      </select>
      <select aria-label="Event importance" value={impact} onChange={(e) => setImpact(e.target.value)}>
        <option value="">All impact</option><option value="high">High</option><option value="medium">Medium</option><option value="low">Low</option><option value="unknown">Unknown</option>
      </select>
      <span title="Visible / loaded events">{visibleCount}/{events.length}</span>
    </div>
    {error && <div className="econ-error" role="alert">Refresh failed. {snapshot ? 'Showing retained snapshot; it may be stale.' : 'Calendar unavailable. Use Refresh to retry.'}<small>{error}</small></div>}
    <div className="econ-scroll" tabIndex={0} aria-label="Economic event observations" aria-busy={loading}>
      {loading && !snapshot && <div className="empty" role="status">Loading economic events…</div>}
      {snapshot && !groups.length && <div className="empty">{events.length ? 'No loaded events match these filters.' : 'No events in the received calendar response.'}</div>}
      {!!groups.length && <table className="t econ-table" aria-label="Economic events in UTC">
        <colgroup><col style={{ width: '17%' }} /><col style={{ width: '10%' }} /><col style={{ width: '40%' }} /><col style={{ width: '11%' }} /><col style={{ width: '11%' }} /><col style={{ width: '11%' }} /></colgroup>
        <thead><tr><th scope="col">UTC</th><th scope="col">Country</th><th scope="col">Event / impact</th><th scope="col" className="r">Actual</th><th scope="col" className="r" title="Forecast">Fcst</th><th scope="col" className="r" title="Previous">Prev</th></tr></thead>
        {groups.map((group) => <tbody key={group.phase} aria-label={group.phase}>
          <tr className="econ-group"><th colSpan={6} scope="rowgroup">{group.phase}<small>{group.events.length}</small></th></tr>
          {group.events.map((event, index) => {
            const time = economicEventTime(event, snapshot?.timezone);
            const importance = eventImpact(event);
            const rawTime = [event.date, event.time, event.timezone ?? snapshot?.timezone].filter(Boolean).join(' ');
            const title = event.title ?? event.event ?? 'Unnamed event';
            return <tr key={`${event.id ?? title}-${index}`}>
              <td title={time === null ? `Time / timezone unverified: ${rawTime || 'not supplied'}` : new Date(time).toISOString()}>{eventTimeLabel(event, snapshot?.timezone)}</td>
              <td title={`${event.country || 'Country not supplied'}${event.currency ? ` · ${event.currency}` : ''}`}>{event.country || '—'}{event.currency && event.currency !== event.country && <small>{event.currency}</small>}</td>
              <th scope="row" className="econ-event" title={`${title} · Source: ${event.source ?? snapshot?.source ?? 'not supplied'}`}><strong>{title}</strong><small className={`econ-impact econ-impact-${importance}`}>{importance === 'unknown' ? 'Impact unknown' : importance}</small></th>
              <td className="r" title={eventValue(event.actual)}>{eventValue(event.actual)}</td><td className="r" title={eventValue(event.forecast)}>{eventValue(event.forecast)}</td><td className="r" title={eventValue(event.previous)}>{eventValue(event.previous)}</td>
            </tr>;
          })}
        </tbody>)}
      </table>}
    </div>
  </div>;
}
