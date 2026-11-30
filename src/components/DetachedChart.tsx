import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { connectSocket, loadMarket, loadOrderbook, loadOverview, selectSymbol, selectTf } from "../lib/data";
import { getState, setState, useStore } from "../lib/store";
import { ChartHeader, PriceChart } from "./Charts";
import { BookPanel, Tape } from "./Monitor";
import { TickPulse } from "./TickPulse";
import { BrandMark } from "./TopBar";

export type DetachedLayout = "chart" | "chart-book" | "chart-book-tape" | "chart-quad";

export function clampSidebarWidth(width: number, totalWidth: number): number {
  const minWidth = 180;
  const maxWidth = Math.max(minWidth, Math.min(700, totalWidth - 320));
  return Math.max(minWidth, Math.min(maxWidth, Math.round(width)));
}

export function clampBookRatio(percent: number): number {
  return Math.max(25, Math.min(80, Math.round(percent)));
}

export function DetachedChart() {
  const searchParams = typeof window !== "undefined" ? new URLSearchParams(window.location.search) : null;
  const initialSymbol = searchParams?.get("symbol") || "BTCUSDT_SPOT";
  const windowId = searchParams?.get("windowId") || "1";
  const symbol = useStore((s) => s.symbol) || initialSymbol;
  const socket = useStore((s) => s.socket);

  // Layout preset: chart only, chart + book, chart + book + tape, quad
  const [layout, setLayout] = useState<DetachedLayout>(() => {
    try {
      const saved = localStorage.getItem("orca_detached_layout");
      if (saved === "chart" || saved === "chart-book" || saved === "chart-book-tape" || saved === "chart-quad") {
        return saved;
      }
    } catch {}
    return "chart-book";
  });

  // Draggable sidebar width (pixels)
  const [sidebarWidth, setSidebarWidth] = useState<number>(() => {
    try {
      const saved = localStorage.getItem("orca_detached_sidebar_w");
      if (saved) {
        const parsed = parseInt(saved, 10);
        if (Number.isFinite(parsed)) return clampSidebarWidth(parsed, typeof window !== "undefined" ? window.innerWidth : 1200);
      }
    } catch {}
    return 310;
  });

  // Draggable vertical ratio for order book vs tape (percentage 25% - 80%)
  const [bookRatio, setBookRatio] = useState<number>(() => {
    try {
      const saved = localStorage.getItem("orca_detached_book_ratio");
      if (saved) {
        const parsed = parseInt(saved, 10);
        if (Number.isFinite(parsed)) return clampBookRatio(parsed);
      }
    } catch {}
    return 55;
  });

  const [isDraggingH, setIsDraggingH] = useState(false);
  const [isDraggingV, setIsDraggingV] = useState(false);

  const isDraggingHRef = useRef(false);
  const startXRef = useRef(0);
  const startWidthRef = useRef(sidebarWidth);

  const isDraggingVRef = useRef(false);
  const startYRef = useRef(0);
  const startRatioRef = useRef(bookRatio);
  const asideRef = useRef<HTMLElement>(null);

  const switchLayout = (next: DetachedLayout) => {
    setLayout(next);
    try {
      localStorage.setItem("orca_detached_layout", next);
    } catch {}
  };

  // Horizontal drag resizing (adjust sidebar width against chart)
  const handleMouseDownH = (e: React.MouseEvent) => {
    e.preventDefault();
    isDraggingHRef.current = true;
    setIsDraggingH(true);
    startXRef.current = e.clientX;
    startWidthRef.current = sidebarWidth;

    const onMouseMove = (moveEvent: MouseEvent) => {
      if (!isDraggingHRef.current) return;
      const delta = startXRef.current - moveEvent.clientX;
      const nextW = clampSidebarWidth(startWidthRef.current + delta, window.innerWidth);
      setSidebarWidth(nextW);
    };

    const onMouseUp = () => {
      if (isDraggingHRef.current) {
        isDraggingHRef.current = false;
        setIsDraggingH(false);
        try {
          localStorage.setItem("orca_detached_sidebar_w", String(sidebarWidth));
        } catch {}
      }
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  // Vertical drag resizing (adjust ratio between Book and Tape)
  const handleMouseDownV = (e: React.MouseEvent) => {
    e.preventDefault();
    if (!asideRef.current) return;
    isDraggingVRef.current = true;
    setIsDraggingV(true);
    startYRef.current = e.clientY;
    startRatioRef.current = bookRatio;

    const asideHeight = asideRef.current.clientHeight || 500;

    const onMouseMove = (moveEvent: MouseEvent) => {
      if (!isDraggingVRef.current) return;
      const deltaY = moveEvent.clientY - startYRef.current;
      const deltaPercent = (deltaY / asideHeight) * 100;
      const nextRatio = clampBookRatio(startRatioRef.current + deltaPercent);
      setBookRatio(nextRatio);
    };

    const onMouseUp = () => {
      if (isDraggingVRef.current) {
        isDraggingVRef.current = false;
        setIsDraggingV(false);
        try {
          localStorage.setItem("orca_detached_book_ratio", String(bookRatio));
        } catch {}
      }
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("mouseup", onMouseUp);
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("mouseup", onMouseUp);
  };

  const detachAnother = async () => {
    try {
      await invoke("detach_chart_window", { symbol, title: `Orca Chart — ${symbol}` });
    } catch (e) {
      console.warn("Detach failed:", e);
    }
  };

  useEffect(() => {
    if (getState().symbol !== initialSymbol) {
      setState({ symbol: initialSymbol });
    }
    let stop: (() => void)[] = [];
    (async () => {
      try {
        const user = await invoke<any>("auth_status");
        setState({ auth: { checked: true, user } });
      } catch {}
      await loadOverview().catch(() => {});
      stop = [connectSocket()];
      void loadMarket();
      void loadOrderbook();
    })();

    const timer = setInterval(() => {
      if (!document.hidden) {
        void loadMarket();
        void loadOrderbook();
      }
    }, 4_000);

    return () => {
      clearInterval(timer);
      stop.forEach((fn) => fn());
    };
  }, [initialSymbol]);

  return (
    <div
      className="orca-app-shell"
      style={{
        background: "var(--bg)",
        display: "flex",
        flexDirection: "column",
        height: "100vh",
        overflow: "hidden",
        userSelect: isDraggingH || isDraggingV ? "none" : "auto",
      }}
    >
      {/* Titlebar with Customizable Grid Controls */}
      <header className="cmdbar" style={{ height: 38, borderBottom: "1px solid var(--line)", padding: "0 10px", display: "flex", alignItems: "center", gap: 8 }}>
        <div className="brand" style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <BrandMark />
          <span className="brand-name" style={{ fontSize: "12px", letterSpacing: "0.05em" }}>
            ORCA <i>CHART #{windowId}</i>
          </span>
          <span className="sym" style={{ fontSize: "14px", fontWeight: 700, marginLeft: 6, color: "var(--amber)" }}>
            {symbol}
          </span>
        </div>

        {/* Customizable Grid Layout Switcher */}
        <div className="seg" role="tablist" aria-label="Detached layout grid" style={{ marginLeft: 12 }}>
          <button
            type="button"
            className={layout === "chart" ? "on" : ""}
            onClick={() => switchLayout("chart")}
            title="1 Panel: Full-width Candlestick Chart"
            style={{ fontSize: "10px", padding: "1px 6px" }}
          >
            1 CHART
          </button>
          <button
            type="button"
            className={layout === "chart-book" ? "on" : ""}
            onClick={() => switchLayout("chart-book")}
            title="2 Panels: Chart + Attached L2 Order Book"
            style={{ fontSize: "10px", padding: "1px 6px" }}
          >
            + L2 BOOK
          </button>
          <button
            type="button"
            className={layout === "chart-book-tape" ? "on" : ""}
            onClick={() => switchLayout("chart-book-tape")}
            title="3 Panels: Chart + L2 Book + Live Trade Tape"
            style={{ fontSize: "10px", padding: "1px 6px" }}
          >
            + BOOK & TAPE
          </button>
          <button
            type="button"
            className={layout === "chart-quad" ? "on" : ""}
            onClick={() => switchLayout("chart-quad")}
            title="4 Panels: Chart + Book + Tape + Metrics Matrix"
            style={{ fontSize: "10px", padding: "1px 6px" }}
          >
            QUAD GRID
          </button>
        </div>

        {layout !== "chart" && (
          <button
            type="button"
            className="kbtn mini"
            style={{ fontSize: "10px", padding: "0 5px" }}
            onClick={() => {
              setSidebarWidth(310);
              setBookRatio(55);
              try {
                localStorage.setItem("orca_detached_sidebar_w", "310");
                localStorage.setItem("orca_detached_book_ratio", "55");
              } catch {}
            }}
            title="Reset dragged panels to default widths"
          >
            RESET DOCK
          </button>
        )}

        {/* Detach Another Window Button */}
        <button
          type="button"
          className="kbtn mini amber"
          style={{ fontSize: "10px", padding: "0 6px", display: "inline-flex", alignItems: "center", gap: 3 }}
          onClick={detachAnother}
          title="Pop out another independent chart window for multi-monitor display"
        >
          + NEW WINDOW
        </button>

        <div className="ph-r" style={{ marginLeft: "auto", display: "flex", gap: 8, alignItems: "center" }}>
          <span className="live">
            {socket.connected && <span className="pulse" />}
            {socket.connected ? "STREAM LIVE" : "CONNECTING…"}
          </span>
        </div>
      </header>

      {/* Main Multi-Panel Workspace */}
      <main style={{ flex: 1, display: "flex", minHeight: 0, padding: "4px", gap: 0, position: "relative", overflow: "hidden" }}>

        {/* Left Side: Candlestick Chart */}
        <section className="pnl" style={{ flex: 1, display: "flex", flexDirection: "column", minHeight: 0, minWidth: 320 }}>
          <ChartHeader />
          <PriceChart />
        </section>

        {/* Resizable Splitter (Draggable Column Divider) */}
        {layout !== "chart" && (
          <div
            role="separator"
            aria-orientation="vertical"
            aria-label="Drag to resize chart and side panels"
            onMouseDown={handleMouseDownH}
            title="Drag horizontally to resize dock width"
            style={{
              width: 6,
              cursor: "col-resize",
              flexShrink: 0,
              display: "flex",
              justifyContent: "center",
              alignItems: "center",
              background: isDraggingH ? "var(--amber)" : "transparent",
              transition: isDraggingH ? "none" : "background 0.15s ease",
              position: "relative",
              zIndex: 30,
            }}
          >
            <div
              style={{
                width: 1,
                height: "100%",
                background: isDraggingH ? "var(--amber)" : "var(--line)",
              }}
            />
          </div>
        )}

        {/* Right Side: Attached Dock (L2 Order Book / Tape / Quad) */}
        {layout !== "chart" && (
          <aside
            ref={asideRef}
            style={{
              width: sidebarWidth,
              display: "flex",
              flexDirection: "column",
              gap: 0,
              minHeight: 0,
              flexShrink: 0,
              position: "relative",
            }}
          >
            {/* L2 Order Book Panel */}
            <section
              className="pnl"
              style={{
                height: layout === "chart-book" ? "100%" : `${bookRatio}%`,
                display: "flex",
                flexDirection: "column",
                minHeight: 120,
                overflow: "hidden",
              }}
            >
              <div className="pb scroll" style={{ flex: 1, padding: 0 }}>
                <BookPanel />
              </div>
            </section>

            {/* Vertical Resizer between Book and Tape */}
            {layout !== "chart-book" && (
              <div
                role="separator"
                aria-orientation="horizontal"
                aria-label="Drag to resize height ratio between book and tape"
                onMouseDown={handleMouseDownV}
                title="Drag vertically to resize panel heights"
                style={{
                  height: 6,
                  cursor: "row-resize",
                  flexShrink: 0,
                  display: "flex",
                  justifyContent: "center",
                  alignItems: "center",
                  background: isDraggingV ? "var(--amber)" : "transparent",
                  transition: isDraggingV ? "none" : "background 0.15s ease",
                  position: "relative",
                  zIndex: 30,
                }}
              >
                <div
                  style={{
                    height: 1,
                    width: "100%",
                    background: isDraggingV ? "var(--amber)" : "var(--line)",
                  }}
                />
              </div>
            )}

            {/* Bottom Panel: Live Trade Tape or Quad Panels */}
            {layout === "chart-book-tape" && (
              <section
                className="pnl"
                style={{
                  flex: 1,
                  display: "flex",
                  flexDirection: "column",
                  minHeight: 100,
                  overflow: "hidden",
                }}
              >
                <div className="pb scroll" style={{ flex: 1, padding: 0 }}>
                  <Tape />
                </div>
              </section>
            )}

            {layout === "chart-quad" && (
              <div style={{ flex: 1, display: "grid", gridTemplateRows: "1fr auto", minHeight: 100, gap: 4 }}>
                <section className="pnl" style={{ display: "flex", flexDirection: "column", minHeight: 0, overflow: "hidden" }}>
                  <div className="pb scroll" style={{ flex: 1, padding: 0 }}>
                    <Tape />
                  </div>
                </section>
                <section className="pnl" style={{ minHeight: 56, overflow: "hidden" }}>
                  <TickPulse />
                </section>
              </div>
            )}
          </aside>
        )}
      </main>
    </div>
  );
}
