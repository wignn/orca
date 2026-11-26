import { lazy, Suspense, useState } from "react";
import { ValidationView } from "./Validation";

const VesselMap = lazy(() => import("./maritime/VesselMap"));

export function VesselsWorkspace() {
  const [view, setView] = useState<"vessels" | "validation">("vessels");
  return <>
    <nav aria-label="Vessel views" style={{ display: "flex", gap: 4, padding: "6px 10px 0" }}>
      <button className={`kbtn ${view === "vessels" ? "amber" : ""}`} aria-pressed={view === "vessels"} onClick={() => setView("vessels")}>Vessel Map</button>
      <button className={`kbtn ${view === "validation" ? "amber" : ""}`} aria-pressed={view === "validation"} onClick={() => setView("validation")}>Validation</button>
    </nav>
    {view === "validation" ? <ValidationView /> : <Suspense fallback={<main className="view on"><div className="empty">Loading vessel map…</div></main>}><VesselMap /></Suspense>}
  </>;
}
