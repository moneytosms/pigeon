import "./carrier.css";

// Named parts of the same original artwork used for the favicon and native
// export. There is no HTML injection or inline script in the SVG.
export function Carrier({ labelled = false }: { labelled?: boolean }) {
  return (
    <svg
      className="carrier"
      viewBox="0 0 128 128"
      role={labelled ? "img" : undefined}
      aria-label={labelled ? "Pigeon" : undefined}
      aria-hidden={!labelled}
      focusable="false"
    >
      <use href="./pigeon.svg#base" />
      <g className="carrier-head">
        <use href="./pigeon.svg#head" />
        <g className="carrier-eyes">
          <use href="./pigeon.svg#eyes" />
        </g>
      </g>
      <g className="carrier-mail">
        <use href="./pigeon.svg#mail" />
      </g>
      <use href="./pigeon.svg#wings" />
    </svg>
  );
}
