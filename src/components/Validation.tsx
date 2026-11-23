export function ValidationView() {
  return <main className="view on">
    <div className="toolbar"><span className="code">VALID</span><b>Model validation</b></div>
    <section className="pnl"><div className="ph"><span className="code">DATA</span>Validation results</div>
      <div className="empty">No validation results are connected. Hourly edge, probe pass rates, and verification claims are unavailable.</div>
    </section>
  </main>;
}
