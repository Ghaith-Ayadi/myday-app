import React, { lazy, Suspense, useEffect, useState } from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "./styles.css";
import { invoke } from "@tauri-apps/api/core";

// Forward errors from the web view to the app's log, so they can be read without a debugger.
if ("__TAURI_INTERNALS__" in window) {
  const send = (level: string, message: string) => invoke("client_log", { level, message }).catch(() => undefined);
  // Crash reports (only sent if the person switched them on; the app scrubs the message first).
  const report = (message: string, source?: string, line?: number) => invoke("telemetry_js_error", { message, source: source ?? null, line: line ?? null }).catch(() => undefined);
  window.addEventListener("error", (e) => {
    send("error", `${e.message} at ${e.filename}:${e.lineno}`);
    report(String(e.message), e.filename, e.lineno);
  });
  // Usage numbers (kept only if the person switched them on): time with a MyDay window in front,
  // and which screen this window is. Seconds are flushed every minute and on blur.
  const bump = (key: string, n: number) => invoke("telemetry_bump", { key, n }).catch(() => undefined);
  let since = document.hasFocus() ? Date.now() : 0;
  const flush = () => {
    if (since) {
      const s = Math.round((Date.now() - since) / 1000);
      if (s > 0) bump("myday_secs", Math.min(s, 3600));
      since = document.hasFocus() ? Date.now() : 0;
    }
  };
  window.addEventListener("focus", () => {
    flush();
    since = Date.now();
    const screen = (location.hash.replace(/^#/, "").split("/")[0] || "popover").toLowerCase();
    bump(`screen.${screen.replace(/[^a-z_-]/g, "").slice(0, 24) || "popover"}`, 1);
  });
  window.addEventListener("blur", () => {
    flush();
    since = 0;
  });
  // The iPhone's web view gets no focus or blur: count the time the app is on screen instead.
  document.addEventListener("visibilitychange", () => {
    flush();
    since = document.visibilityState === "visible" && document.hasFocus() ? Date.now() : 0;
  });
  window.setInterval(flush, 60_000);
  window.addEventListener("unhandledrejection", (e) => {
    const r = (e as PromiseRejectionEvent).reason;
    send("error", `unhandled: ${String(r)}`);
    // Tauri commands reject with plain strings: send the text too (Rust scrubs quotes, paths,
    // links, emails and numbers before it leaves), so a report says what failed, not just "string".
    const what = r instanceof Error ? `${r.name}: ${r.message}` : typeof r === "string" ? r : typeof r;
    const screen = (location.hash.replace(/^#/, "").split("/")[0] || "popover").slice(0, 24);
    report(`unhandled on ${screen}: ${what.slice(0, 200)}`);
  });
  const orig = console.error.bind(console);
  console.error = (...a: unknown[]) => {
    send("error", a.map(String).join(" "));
    orig(...a);
  };
}
import "./md/myday.css";
import App from "./App";
import { api } from "./api";
import DayApp from "./md/DayApp";
import Journal from "./md/home/HomeA";
import Onboarding from "./md/Onboarding";
import Phone from "./md/phone/PhoneHome";
import Plans from "./md/Plans";
import Contribute from "./md/Contribute";
import WhatsNew from "./whatsnew/WhatsNewWindow";

// The onboarding review page and its frames: hidden, linked from nowhere, loaded only when opened.
const FlowsPage = lazy(() => import("./md/flows/FlowsPage"));
const FlowFrame = lazy(() => import("./md/flows/FlowFrame"));

const search = new URLSearchParams(location.search);
const isPhone = /iPhone|iPad|iPod/.test(navigator.userAgent) || search.has("phone");

type Route = "popover" | "day" | "welcome" | "phone" | "plans" | "contribute" | "whats-new" | "flows" | "flow-frame";

function route(): Route {
  if (search.has("flowframe")) return "flow-frame";
  if (search.has("flows") || location.hash === "#flows") return "flows";
  if (isPhone) return "phone";
  // Settings is a page of the main window now: "#settings/<place>" lands there.
  if (location.hash === "#settings" || location.hash.startsWith("#settings/")) {
    history.replaceState(null, "", `#day/view/settings${location.hash.slice("#settings".length)}`);
  }
  const h = location.hash;
  if (h === "#welcome") return "welcome";
  if (h === "#plans" || h.startsWith("#plans/")) return "plans"; // review screens for plans and paid entry
  if (h === "#contribute") return "contribute";
  if (h === "#whats-new") return "whats-new";
  if (h === "#day" || h.startsWith("#day/")) return "day";
  return "popover";
}

function legacyHome() {
  try {
    return localStorage.getItem("myday-home") === "legacy";
  } catch {
    return false;
  }
}

function Root() {
  const [r, setR] = useState<Route>(route);
  useEffect(() => {
    const on = () => setR(route());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  // ⌘⌥⇧O in the main window opens the onboarding review page (#flows).
  useEffect(() => {
    if (isPhone) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.altKey && e.shiftKey && e.code === "KeyO" && (location.hash === "#day" || location.hash.startsWith("#day/"))) {
        e.preventDefault();
        location.hash = "flows";
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  useEffect(() => {
    // Day, Welcome and the phone are documents that scroll; the popover keeps styles.css.
    document.documentElement.classList.toggle("m-page", r === "day" || r === "welcome" || r === "phone" || r === "plans" || r === "contribute" || r === "whats-new" || r === "flows" || r === "flow-frame");
    document.title = r === "welcome" ? "Welcome to MyDay" : r === "whats-new" ? "What's new in MyDay" : "MyDay";
  }, [r]);
  // The Day window is the Journal home; the old lanes-and-totals page stays reachable until the
  // "Home screen theme" setting exists (localStorage myday-home = "legacy").
  if (r === "flows" || r === "flow-frame")
    return <Suspense fallback={null}>{r === "flows" ? <FlowsPage /> : <FlowFrame />}</Suspense>;
  if (r === "day") return legacyHome() ? <DayApp /> : <Journal />;
  if (r === "welcome") return <Onboarding />;
  if (r === "phone") return <Phone />;
  if (r === "plans") return <Plans />;
  if (r === "contribute") return <Contribute />;
  if (r === "whats-new") return <WhatsNew />;
  return <Popover />;
}

/** The popover page lives between glances (the app hides it instead of closing it). Each time it
 * hides, its card is rebuilt while nobody sees it, so the next click opens on a plain Today with
 * no open menus or cards; the last day it drew is kept and shows at once. */
function Popover() {
  const [n, setN] = useState(0);
  useEffect(() => api.onGlanceHidden(() => setN((x) => x + 1)), []);
  return <App key={n} />;
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Root />
  </React.StrictMode>,
);
