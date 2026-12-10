/** Entry for the home-screen explorations: home-a.html renders Option A, home-b.html Option B. */
import React, { lazy, Suspense } from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/bricolage-grotesque/latin-500.css";
import "@fontsource/bricolage-grotesque/latin-600.css";
// The app's base styles, as in src/main.tsx: Settings rows and switches need them.
import "../../styles.css";
import "../myday.css";
import "./home.css";

const HomeA = lazy(() => import("./HomeA"));
const HomeB = lazy(() => import("./HomeB"));
const opt = document.body.dataset.option;
document.documentElement.classList.add("m-page");
// Dark is the default whatever the Mac's appearance (Ayadi, Dec 10), so the app's own pieces (quick check,
// Settings) go dark too instead of following the system. Preview only: ?theme=light shows light.
const theme = new URLSearchParams(location.search).get("theme");
document.documentElement.dataset.theme = theme === "light" ? "light" : "dark";
// Preview only: ?layout=0 shows the bento of round 6; the open layout is the default since Dec 10.
if (new URLSearchParams(location.search).get("layout") === "0") document.documentElement.dataset.layout = "0";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <Suspense fallback={null}>{opt === "b" ? <HomeB /> : <HomeA />}</Suspense>
  </React.StrictMode>,
);
