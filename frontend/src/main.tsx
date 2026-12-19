import React from "react";
import ReactDOM from "react-dom/client";
import { DirectionProvider } from "@/components/foundations/direction/direction";
import { Toaster } from "@/components/base/toast/toast";
import App from "./App";
import "./index.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <DirectionProvider locale="ar">
      <App />
      <Toaster position="bottom-left" />
    </DirectionProvider>
  </React.StrictMode>,
);
