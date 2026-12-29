import React from "react";
import ReactDOM from "react-dom/client";
import SpeakingOverlay from "./SpeakingOverlay";
import "@/i18n";

// The player floats over other apps, so a stray right-click must not open the
// browser's menu (Refresh, Print, ...). Development builds keep it for Inspect.
if (import.meta.env.PROD) {
  window.addEventListener("contextmenu", (event) => event.preventDefault());
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <SpeakingOverlay />
  </React.StrictMode>,
);
