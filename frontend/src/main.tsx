import React from "react";
import ReactDOM from "react-dom/client";
import { DirectionProvider } from "@/shared/ui/foundations/direction/direction";
import { Toaster } from "@/shared/ui/base/toast/toast";
import App from "@/app/App";
import "./index.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <DirectionProvider locale="ar">
      <App />
      <Toaster position="bottom-left" />
    </DirectionProvider>
  </React.StrictMode>,
);
