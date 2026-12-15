// Pixel sprites for watched agents: 10x10 maps drawn as SVG rects, so no
// image is loaded and nothing from an agent is ever rendered as markup.
// b = body color, d = dark, w = light, a = accent.
const MAPS: Record<string, string[]> = {
  pigeon: [
    "..........",
    "...bbb....",
    "..bwdbb...",
    "..bbbbaa..",
    "...bbb....",
    "..bbbbbb..",
    ".bbbbbbbb.",
    ".bbwwbbbb.",
    "..bbbbbb..",
    "...a..a...",
  ],
  owl: [
    ".b......b.",
    ".bbbbbbbb.",
    "bwwbbbbwwb",
    "bwdbbbbwdb",
    "bbbbaabbbb",
    ".bbbbbbbb.",
    ".bwbwbwbb.",
    ".bbbbbbbb.",
    "..bbbbbb..",
    "..a....a..",
  ],
  crow: [
    "..........",
    "....bbb...",
    "...bdbbb..",
    "..aabbbb..",
    "....bbbb..",
    "...bbbbbb.",
    "..bbbbbbbb",
    "..bbbbbbb.",
    "...bbbbb..",
    "....a.a...",
  ],
  parrot: [
    "...bbb....",
    "..bbbbb...",
    "..bwdbaa..",
    "..bbbbaa..",
    "...bbbb...",
    "..bwwbbb..",
    "..bwwbbb..",
    "...bbbb...",
    "....bb....",
    "...a..a...",
  ],
  robot: [
    "....aa....",
    "....d.....",
    ".bbbbbbbb.",
    ".bwwbbwwb.",
    ".bwdbbwdb.",
    ".bbbbbbbb.",
    ".bbddddbb.",
    "..bbbbbb..",
    ".b.bbbb.b.",
    "...b..b...",
  ],
  ghost: [
    "..........",
    "...bbbb...",
    "..bbbbbb..",
    ".bbwbbwbb.",
    ".bbdbbdbb.",
    ".bbbbbbbb.",
    ".bbbaabbb.",
    ".bbbbbbbb.",
    ".bb.bb.bb.",
    ".b..b..b..",
  ],
  slime: [
    "..........",
    "..........",
    "....bb....",
    "...bbbb...",
    "..bbbbbb..",
    ".bbwbbwbb.",
    ".bbdbbdbb.",
    "bbbbaabbbb",
    "bbbbbbbbbb",
    ".bbbbbbbb.",
  ],
  cat: [
    ".b......b.",
    ".bb....bb.",
    ".bbbbbbbb.",
    ".bwdbbwdb.",
    ".bbbbbbbb.",
    ".bbbaabbb.",
    "..bbbbbb..",
    "..bbbbbb..",
    "..bbbbbb.b",
    "..b.b.bbb.",
  ],
};

export const PALETTE: Record<string, string> = {
  coral: "#ff8a7a",
  amber: "#f2c14e",
  lime: "#a3d977",
  teal: "#4fd1c5",
  sky: "#7cc4ff",
  violet: "#b39dff",
  rose: "#ff8fc2",
  slate: "#9aa7bd",
};

export function Sprite({
  sprite,
  color,
  size = 36,
  label,
  x,
  y,
}: {
  sprite: string;
  color: string;
  size?: number;
  label?: string;
  x?: number;
  y?: number;
}) {
  const map = MAPS[sprite] ?? MAPS.pigeon;
  const body = PALETTE[color] ?? PALETTE.slate;
  const fill: Record<string, string> = {
    b: body,
    d: "#1b1d24",
    w: "#f6f7fb",
    a: color === "amber" ? PALETTE.coral : PALETTE.amber,
  };
  const cells = [];
  for (let y = 0; y < map.length; y++) {
    for (let x = 0; x < map[y].length; x++) {
      const c = map[y][x];
      if (c !== ".")
        cells.push(
          <rect key={`${x}-${y}`} x={x} y={y} width={1.02} height={1.02} fill={fill[c]} />,
        );
    }
  }
  return (
    <svg
      className="sprite"
      viewBox="0 0 10 10"
      width={size}
      height={size}
      x={x}
      y={y}
      shapeRendering="crispEdges"
      role={label ? "img" : undefined}
      aria-label={label}
      aria-hidden={label ? undefined : true}
    >
      {cells}
    </svg>
  );
}
