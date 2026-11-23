import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

type Event = {
  id?: string;
  title?: string;
  event?: string;
  country?: string;
  currency?: string;
  date?: string;
  time?: string;
  actual?: string | number | null;
  forecast?: string | number | null;
  impact?: string;
};

function eventTime(event: Event): number | null {
  if (!event.date) return null;
  const date = event.time && !event.date.includes("T") ? `${event.date}T${event.time}` : event.date;
  const millis = Date.parse(date);
  return Number.isFinite(millis) ? millis : null;
}

export function MacroCalendarPanel() {
  const [events, setEvents] = useState<Event[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [filter, setFilter] = useState<"ALL" | "HIGH" | "USD">("ALL");
  const [now, setNow] = useState(Date.now());

  useEffect(() => {
    let active = true;
    const refresh = async () => {
      try {
        const response: any = await invoke("pia_get_calendar");
        const payload = response?.data ?? response;
        const rows = payload?.events ?? payload?.items ?? (Array.isArray(payload) ? payload : []);
        if (!Array.isArray(rows)) throw new Error("Invalid calendar response");
        if (active) {
          setEvents([...rows].sort((a, b) => (eventTime(a) ?? Infinity) - (eventTime(b) ?? Infinity)));
          setError(null);
        }
      } catch (reason) {
        if (active) setError(String(reason));
      } finally {
        if (active) setLoading(false);
      }
    };
    refresh();
    const refreshTimer = setInterval(refresh, 5 * 60_000);
    const clock = setInterval(() => setNow(Date.now()), 1000);
    return () => { active = false; clearInterval(refreshTimer); clearInterval(clock); };
  }, []);

  const visible = events.filter((event) => {
    if (filter === "HIGH" && event.impact?.toLowerCase() !== "high") return false;
    if (filter === "USD" && event.currency?.toUpperCase() !== "USD") return false;
    return true;
  });

  return (
    <div className="macro-cal-container">
      <div className="ph"><span className="code">ECON</span>Economic Calendar 
        <span className="ph-r">
          {(["ALL", "HIGH", "USD"] as const).map((value) => <button key={value} className="mini" onClick={() => setFilter(value)} aria-pressed={filter === value}>{value}</button>)}
        </span>
      </div>
      <div className="pb tight scroll cal-table-wrap">
        {error && <div className="empty" title={error}>Calendar unavailable: {error}</div>}
        {!error && !loading && !visible.length && <div className="empty">No calendar events.</div>}
        {loading && <div className="empty">Loading calendar</div>}
        {!!visible.length && <table className="t cal-table">
          <thead><tr><th>Time</th><th>Cur</th><th>Macro Event</th><th>Imp</th><th className="r">Actual</th><th className="r">Fcst</th></tr></thead>
          <tbody>{visible.map((event, index) => {
            const time = eventTime(event);
            const released = time !== null && time < now;
            const impact = (event.impact ?? "low").toLowerCase();
            const currency = (event.currency ?? "—").toUpperCase();
            return <tr key={`${event.id ?? `${event.date}-${event.title ?? event.event}`}-${index}`} className={released ? "row-released" : "row-upcoming"}>
              <td title={time === null ? "Time unavailable" : new Date(time).toLocaleString()}>{time === null ? "—" : new Date(time).toLocaleString("en-GB", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" })}</td>
              <td><span className={`cur-tag cur-${currency.toLowerCase()}`}>{currency}</span></td>
              <td className="cal-event-name" title={event.title ?? event.event ?? ""}><b>{event.title ?? event.event ?? "Unnamed event"}</b></td>
              <td><span className={`impact-badge imp-${impact}`}>{impact === "high" ? "HI" : impact === "medium" ? "MED" : impact.toUpperCase()}</span></td>
              <td className="r">{event.actual ?? "—"}</td><td className="r muted">{event.forecast ?? "—"}</td>
            </tr>;
          })}</tbody>
        </table>}
      </div>
    </div>
  );
}
