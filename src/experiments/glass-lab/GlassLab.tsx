import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";

/**
 * PoC 2.1.2 — interface mínima para validar a transparência nativa.
 *
 * Três regiões lado a lado:
 * 1. Transparente: sem preenchimento, mostra o desktop real.
 * 2. Semitransparente: fundo escuro com alfa 0,45 aplicado pelo CSS.
 * 3. Opaca: mesma cor com alfa 1, como referência de comparação.
 *
 * Todo o estado é local do React; nenhuma chamada IPC é feita.
 */
export default function GlassLab() {
  const [active, setActive] = useState(false);
  const [clicks, setClicks] = useState(0);

  function toggle() {
    setActive((value) => !value);
    setClicks((value) => value + 1);
  }

  return (
    <main className="flex h-full gap-3 p-3">
      <section
        aria-labelledby="transparent-heading"
        className="flex-1 rounded-xl border border-dashed border-white/40 p-3"
      >
        <h2
          id="transparent-heading"
          className="text-xs font-semibold [text-shadow:0_1px_2px_rgb(0_0_0/0.9)]"
        >
          1 · Transparente
        </h2>
      </section>

      <section
        aria-labelledby="translucent-heading"
        className="flex w-[250px] flex-col rounded-xl border border-white/10 bg-[rgba(9,9,11,0.45)] p-4"
      >
        <h2 id="translucent-heading" className="text-xs font-semibold">
          2 · Semitransparente (α 0,45)
        </h2>

        <button
          type="button"
          aria-pressed={active}
          onClick={toggle}
          className="mt-auto cursor-pointer rounded-md bg-zinc-100 px-4 py-2 text-sm font-semibold text-zinc-950 hover:bg-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-zinc-100"
        >
          Alternar estado
        </button>

        <p role="status" className="mt-3 flex items-center gap-2 text-sm text-zinc-100">
          <span
            aria-hidden="true"
            className={`size-2.5 rounded-full ${active ? "bg-green-500" : "bg-zinc-500"}`}
          />
          {active ? "Ligado" : "Desligado"} · cliques: {clicks}
        </p>
      </section>

      <section
        aria-labelledby="opaque-heading"
        className="flex w-[160px] flex-col rounded-xl border border-white/10 bg-[#09090b] p-4"
      >
        <h2 id="opaque-heading" className="text-xs font-semibold">
          3 · Opaca
        </h2>
        <h1 className="mt-3 text-base font-semibold">Glass Lab</h1>
        <p className="text-xs text-zinc-400">PoC 2.1.2 · experimental</p>
        <p className="mt-auto text-xs text-zinc-400">
          Fechar: <kbd className="font-semibold text-zinc-100">Alt+F4</kbd>
        </p>
      </section>
    </main>
  );
}

const DEFAULT_TINT = 65;

type SwitchRowProps = {
  label: string;
  on: boolean;
  busy?: boolean;
  onToggle: () => void;
};

function SwitchRow({ label, on, busy = false, onToggle }: SwitchRowProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-disabled={busy}
      onClick={() => !busy && onToggle()}
      className="effects-switch"
    >
      <span>{label}</span>
      <span aria-hidden="true" className="effects-switch-state">{on ? "Ligada" : "Desligada"}</span>
      <span aria-hidden="true" className="effects-switch-track" />
    </button>
  );
}

/**
 * PoC 2.1.4 — tonalização, borda e sombra, cada uma com liga/desliga próprio.
 *
 * O vidro à esquerda fica vazio de propósito: é onde o efeito é visto e medido.
 * Todo o texto está no cartão opaco, para continuar legível sobre qualquer fundo
 * e com a transparência do Windows desligada.
 *
 * Tonalização e borda são estado visual local. A sombra é outra janela, criada
 * pelo Rust: aqui só se mostra o estado que o comando devolve.
 */
export function EffectsLab({ initial }: { initial: string[] }) {
  const [tint, setTint] = useState(initial.includes("tint"));
  const [strength, setStrength] = useState(DEFAULT_TINT);
  const [border, setBorder] = useState(initial.includes("border"));
  const [shadow, setShadow] = useState(false);
  const [shadowBusy, setShadowBusy] = useState(false);
  const [shadowFailed, setShadowFailed] = useState(false);
  const opened = useRef(false);

  async function changeShadow(visible: boolean) {
    setShadowBusy(true);
    setShadowFailed(false);
    try {
      setShadow(await invoke<boolean>("glass_lab_shadow", { visible }));
    } catch {
      setShadowFailed(true);
    } finally {
      setShadowBusy(false);
    }
  }

  useEffect(() => {
    // O StrictMode repete os efeitos em desenvolvimento; a janela é uma só.
    if (opened.current || !initial.includes("shadow")) return;
    opened.current = true;
    void changeShadow(true);
  }, [initial]);

  return (
    <main
      className="effects-glass"
      data-border={border}
      style={{ backgroundColor: `rgb(9 9 11 / ${tint ? strength / 100 : 0})` }}
    >
      <section aria-labelledby="effects-heading" className="effects-controls">
        <h1 id="effects-heading" className="text-base font-semibold">
          Glass Lab
        </h1>

        <SwitchRow label="Tonalização" on={tint} onToggle={() => setTint(!tint)} />
        <label className="effects-strength">
          <span>Intensidade</span>
          <input
            type="range"
            min={0}
            max={100}
            value={strength}
            disabled={!tint}
            onChange={(event) => setStrength(event.currentTarget.valueAsNumber)}
          />
          <output>{strength}%</output>
        </label>
        <SwitchRow label="Borda" on={border} onToggle={() => setBorder(!border)} />
        <SwitchRow
          label="Sombra"
          on={shadow}
          busy={shadowBusy}
          onToggle={() => void changeShadow(!shadow)}
        />

        <p role="status" className="mt-auto text-xs text-zinc-400">
          {shadowFailed ? "Não foi possível alterar a sombra. Tente de novo." : "Fechar: Alt+F4"}
        </p>
      </section>
    </main>
  );
}

/** Conteúdo da segunda janela: um retângulo vazio, do tamanho da lab, que só projeta a sombra. */
export function ShadowView() {
  return <div className="effects-shadow" />;
}
