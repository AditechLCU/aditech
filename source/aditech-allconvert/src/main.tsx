import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { I18nProvider } from "./i18n";
import "./styles/index.css";

/** Keeps a bug in one page from leaving the window blank. */
class Boundary extends React.Component<{ children: React.ReactNode }, { error: string | null }> {
  state = { error: null as string | null };
  static getDerivedStateFromError(e: unknown) {
    return { error: String((e as Error)?.message ?? e) };
  }
  render() {
    if (!this.state.error) return this.props.children;
    return (
      <div style={{ padding: 40, color: "#e9e9ee", fontFamily: "sans-serif" }}>
        <h2>AllConvert</h2>
        <p style={{ color: "#a6a6b1" }}>Something went wrong / เกิดข้อผิดพลาด</p>
        <pre style={{ whiteSpace: "pre-wrap", color: "#f87171", fontSize: 12 }}>{this.state.error}</pre>
        <button style={{ marginTop: 16, padding: "8px 16px", background: "#d4a72c", border: 0, borderRadius: 8, cursor: "pointer" }} onClick={() => location.reload()}>
          Reload / โหลดใหม่
        </button>
      </div>
    );
  }
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <Boundary>
      <I18nProvider>
        <App />
      </I18nProvider>
    </Boundary>
  </React.StrictMode>,
);
