import React, { Component, type ErrorInfo, type ReactNode } from "react";
import TitleBar from "./components/TitleBar";
import Terminal from "./components/Terminal";
import { DetachedChart } from "./components/DetachedChart";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  hasError: boolean;
  error: Error | null;
}

class TerminalErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  constructor(props: ErrorBoundaryProps) {
    super(props);
    this.state = { hasError: false, error: null };
  }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { hasError: true, error };
  }

  componentDidCatch(error: Error, errorInfo: ErrorInfo) {
    console.error("[TerminalErrorBoundary] Uncaught React Error:", error, errorInfo);
  }

  handleReload = () => {
    window.location.reload();
  };

  render() {
    if (this.state.hasError) {
      return (
        <div
          style={{
            flex: 1,
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            justifyContent: "center",
            background: "var(--bg, #08090b)",
            color: "var(--text, #f0f0ec)",
            fontFamily: "var(--mono, Consolas, monospace)",
            padding: "24px",
            textAlign: "center",
          }}
        >
          <div style={{ color: "var(--amber, #ff9e32)", fontWeight: 700, fontSize: "16px", marginBottom: "8px" }}>
            TERMINAL ENCOUNTERED AN ERROR
          </div>
          <div
            style={{
              color: "var(--muted, #939699)",
              fontSize: "12px",
              maxWidth: "600px",
              background: "var(--panel, #101215)",
              border: "1px solid var(--line, #34383e)",
              padding: "12px 16px",
              borderRadius: "4px",
              marginBottom: "16px",
              wordBreak: "break-all",
            }}
          >
            {this.state.error?.message || "Unknown error occurred"}
          </div>
          <button
            onClick={this.handleReload}
            style={{
              background: "var(--amber, #ff9e32)",
              color: "var(--on-amber, #08090b)",
              border: "none",
              padding: "8px 18px",
              fontWeight: 700,
              fontSize: "12px",
              cursor: "pointer",
              borderRadius: "3px",
              fontFamily: "inherit",
            }}
          >
            RELOAD APPLICATION
          </button>
        </div>
      );
    }

    return this.props.children;
  }
}

export default function App() {
  const isDetached = typeof window !== "undefined" && new URLSearchParams(window.location.search).get("detached") === "chart";

  if (isDetached) {
    return (
      <TerminalErrorBoundary>
        <DetachedChart />
      </TerminalErrorBoundary>
    );
  }

  return (
    <div className="orca-app-shell">
      <TitleBar />
      <TerminalErrorBoundary>
        <Terminal />
      </TerminalErrorBoundary>
    </div>
  );
}
