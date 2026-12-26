import React from "react";
import ReactDOM from "react-dom/client";
import GlassLab, { EffectsLab, ShadowView } from "./GlassLab";

// Sem parâmetros (`--glass-lab` e `--glass-lab-acrylic`), a página é a de sempre.
// Os parâmetros vêm do Rust (`glass_lab.rs`), nunca do usuário.
const params = new URLSearchParams(window.location.search);
const effects = params.get("effects");

function view() {
  if (params.get("view") === "shadow") return <ShadowView />;
  if (effects !== null) return <EffectsLab initial={effects.split(",")} />;
  return <GlassLab />;
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{view()}</React.StrictMode>,
);
