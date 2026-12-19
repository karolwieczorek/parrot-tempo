// An 18 x 16 pixel parrot facing right, with its beak shut. The eye is a
// separate layer so SpeakingOverlay.css can make it blink.
const HEAD = [
  "......DD..........",
  "....DDLDDD........",
  "...DLLLLLGD.......",
  "..DLLGGGGGGD......",
  ".DLGGGGGGGGGDDD...",
  ".DGGGGGGGGGDBBBDD.",
  "DGGGGGGGGGDBBBBBD.",
  "DGGGGGGGGGDBBBBBBD",
  "DGGGGGGGGGDBBBBBBD",
  "DGGGPPGGGGDBBBBBBD",
  "DGGGGGGGGGDMMMMBBD",
  "DGGGGGGGGGGDDDDBD.",
  ".DGGGGGGGGGG...D..",
  ".DGGGGGGGGGD......",
  "..DDGGGGGDD.......",
  "....DDDDD.........",
];

const COLORS: Record<string, string> = {
  D: "#1d3512",
  L: "#c4f2a2",
  G: "#86d158",
  P: "#f4a3b5",
  B: "#efe4cb",
  M: "#dccfae",
  W: "#ffffff",
  K: "#0d0f0c",
};

type Pixel = [x: number, y: number, color: string];

const HEAD_PIXELS: Pixel[] = HEAD.flatMap((row, y) =>
  [...row].flatMap((color, x): Pixel[] =>
    color === "." ? [] : [[x, y, color]],
  ),
);
const EYE_OPEN: Pixel[] = [
  [6, 6, "W"],
  [7, 6, "K"],
  [6, 7, "K"],
  [7, 7, "K"],
  [6, 8, "K"],
  [7, 8, "K"],
];
const EYE_CLOSED: Pixel[] = [
  [6, 8, "D"],
  [7, 8, "D"],
];

function Pixels({ pixels }: { pixels: Pixel[] }) {
  return pixels.map(([x, y, color]) => (
    <rect
      key={`${x},${y}`}
      x={x}
      y={y}
      width={1}
      height={1}
      fill={COLORS[color]}
    />
  ));
}

/** The mascot. In the overlay it blinks while Parrot prepares speech and
 * closes its eyes while speech is paused; `small` is the expanded panel's
 * header size. Elsewhere, `className` sizes it and its eyes stay open. */
export function PixelParrot({
  small = false,
  className,
}: {
  small?: boolean;
  className?: string;
}) {
  return (
    <svg
      className={className ?? (small ? "parrot small" : "parrot")}
      viewBox="0 0 18 16"
      shapeRendering="crispEdges"
      aria-hidden="true"
    >
      <Pixels pixels={HEAD_PIXELS} />
      <g className="eye-open">
        <Pixels pixels={EYE_OPEN} />
      </g>
      {/* Hidden unless the overlay's stylesheet shows it. */}
      <g className="eye-closed" visibility="hidden">
        <Pixels pixels={EYE_CLOSED} />
      </g>
    </svg>
  );
}
