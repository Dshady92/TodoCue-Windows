import type { Priority } from "../types";

/** Signature TodoCue signal-orange open ring + cue dot */
export function CueMark({ size = 22 }: { size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 28 28"
      fill="none"
      aria-hidden="true"
    >
      <path
        d="M 21.8 11.2 A 8.5 8.5 0 1 1 17.2 6.0"
        stroke="#F26A2E"
        strokeWidth="3.2"
        strokeLinecap="round"
      />
      <circle cx="21.4" cy="7.2" r="2.6" fill="#F26A2E" />
    </svg>
  );
}

/** Dial dotted radial progress gauge (18 dots around a dial) */
export function DialGauge({
  completed,
  total,
}: {
  completed: number;
  total: number;
}) {
  const dots = 16;
  const ratio = total > 0 ? completed / total : 0;
  const filled = Math.round(ratio * dots);
  const cx = 28;
  const cy = 28;
  const r = 21;

  return (
    <div style={{ position: "relative", width: 56, height: 56, flexShrink: 0 }}>
      <svg width="56" height="56" viewBox="0 0 56 56" aria-hidden="true">
        {Array.from({ length: dots }).map((_, i) => {
          const angle = (i / dots) * Math.PI * 2 - Math.PI / 2;
          const x = cx + Math.cos(angle) * r;
          const y = cy + Math.sin(angle) * r;
          const active = i < filled;
          return (
            <circle
              key={i}
              cx={x}
              cy={y}
              r={active ? 2.4 : 1.7}
              fill={active ? "#F26A2E" : "rgba(128,128,128,0.34)"}
            />
          );
        })}
      </svg>
      <div
        style={{
          position: "absolute",
          inset: 0,
          display: "grid",
          placeItems: "center",
          fontFamily: "Michroma, sans-serif",
          fontSize: 10,
          color: "var(--text)",
        }}
      >
        {completed}/{total}
      </div>
    </div>
  );
}

export function CheckCircle({
  checked,
  priority,
  onClick,
  title,
}: {
  checked: boolean;
  priority: Priority;
  onClick: (e: React.MouseEvent) => void;
  title?: string;
}) {
  return (
    <button
      type="button"
      className={`check-btn ${priority} ${checked ? "checked" : ""}`}
      onClick={onClick}
      title={title}
      aria-label={title}
    >
      {checked && (
        <svg width="11" height="11" viewBox="0 0 12 12" fill="none">
          <path
            d="M2.2 6.2L4.8 8.8L9.8 3.4"
            stroke="currentColor"
            strokeWidth="2.1"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      )}
    </button>
  );
}
