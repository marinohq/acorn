import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { Fallback } from "./components/Fallback";
import { giveIdleTime } from "./lib/idle";
import { installNativeFeel } from "./lib/nativeFeel";
import "@fontsource/ibm-plex-sans/400.css";
import "@fontsource/ibm-plex-sans/500.css";
import "@fontsource/ibm-plex-sans/600.css";
import "@fontsource/jetbrains-mono/400.css";
import "@fontsource/jetbrains-mono/700.css";
import "./fonts/symbols.css";
import "./styles/app.css";

installNativeFeel();
giveIdleTime();

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StrictMode>
      <Fallback what="Acorn">
        <App />
      </Fallback>
    </StrictMode>,
  );
}
