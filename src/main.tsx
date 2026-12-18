import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import ErrorBoundary from "./components/ErrorBoundary";
import FullLyrics from "./components/FullLyrics";
import Lemma from "./components/Lemma";
import "./styles/index.css";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary>
      {window.location.hash === "#lyrics" ? <FullLyrics /> : <Lemma />}
    </ErrorBoundary>
  </StrictMode>,
);
