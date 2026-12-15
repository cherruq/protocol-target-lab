import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./style.css";
import App from "./App";
import ProtocolDescriptionProvider from "./framework/ProtocolDescriptionProvider";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ProtocolDescriptionProvider><App /></ProtocolDescriptionProvider>
  </StrictMode>,
);
