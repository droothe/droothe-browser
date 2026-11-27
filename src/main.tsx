import React from "react";
import ReactDOM from "react-dom/client";
import { ConvexProvider, ConvexReactClient } from "convex/react";
import App from "./App";
import { BrowserThemeProvider } from "./theme/BrowserThemeContext";
import { VaultFallbackProvider, VaultProvider } from "./lib/vaultContext";
import "./index.css";

const convexUrl = import.meta.env.VITE_CONVEX_URL as string | undefined;
const convex = convexUrl ? new ConvexReactClient(convexUrl) : null;

ReactDOM.createRoot(document.getElementById("root")!).render(
  <BrowserThemeProvider>
    {convex ? (
      <ConvexProvider client={convex}>
        <VaultProvider>
          <App />
        </VaultProvider>
      </ConvexProvider>
    ) : (
      <VaultFallbackProvider>
        <App />
      </VaultFallbackProvider>
    )}
  </BrowserThemeProvider>,
);
