/** Preview entry for the iPhone Journal layout (phone-a.html); the app itself routes to it from src/main.tsx. */
import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "../myday.css";
import PhoneHome from "./PhoneHome";

document.documentElement.classList.add("m-page");
ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <PhoneHome />
  </React.StrictMode>,
);
