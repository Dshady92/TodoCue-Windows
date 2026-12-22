import React from "react";
import ReactDOM from "react-dom/client";
import "./styles/dial.css";
import { CapsuleApp, CapsuleFlyout } from "./pages/CapsuleApp";
import { PanelApp } from "./pages/PanelApp";

const params = new URLSearchParams(window.location.search);
const view = params.get("window");

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {view === "capsule" ? <CapsuleApp /> : view === "flyout" ? <CapsuleFlyout /> : <PanelApp />}
  </React.StrictMode>,
);
