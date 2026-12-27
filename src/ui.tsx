import type { ReactNode } from "react";

export function Button({
  children,
  onClick,
  disabled,
  kind = "secondary",
}: {
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  kind?: "primary" | "secondary";
}) {
  const look =
    kind === "primary"
      ? "bg-button text-white hover:bg-button-hover disabled:bg-slate-300"
      : "border border-slate-300 bg-panel text-slate-800 hover:bg-slate-100 disabled:text-slate-400";
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={`rounded px-3 py-1.5 text-sm font-medium ${look} disabled:cursor-not-allowed`}
    >
      {children}
    </button>
  );
}

export function Notice({ kind, children }: { kind: "ok" | "error" | "info"; children: ReactNode }) {
  const look = {
    ok: "border-green-300 bg-green-50 text-green-900",
    error: "border-red-300 bg-red-50 text-red-900",
    info: "border-slate-300 bg-slate-50 text-slate-800",
  }[kind];
  return <div className={`rounded border px-3 py-2 text-sm ${look}`}>{children}</div>;
}

export function Row({ label, value }: { label: string; value: ReactNode }) {
  return (
    <tr className="border-b border-slate-100 last:border-0">
      <td className="py-1 pr-6 text-slate-600">{label}</td>
      <td className="py-1 font-medium tabular-nums">{value}</td>
    </tr>
  );
}
