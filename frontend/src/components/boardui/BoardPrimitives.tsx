import React from "react";
import { cx } from "@/utils/cx";

export interface ButtonGroupOption<T extends string> {
  id: T;
  label: string;
  count?: number;
}

export function BoardButtonGroup<T extends string>({
  options,
  value,
  onChange,
  className,
}: {
  options: ButtonGroupOption<T>[];
  value: T;
  onChange: (val: T) => void;
  className?: string;
}) {
  return (
    <div
      role="group"
      className={cx(
        "inline-flex flex-wrap items-center divide-x divide-x-reverse divide-separator-border overflow-hidden rounded-xl border border-border-button-default bg-background-primary-default shadow-xs",
        className,
      )}
    >
      {options.map((opt) => {
        const active = opt.id === value;
        return (
          <button
            key={opt.id}
            type="button"
            onClick={() => onChange(opt.id)}
            className={cx(
              "inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold transition-colors duration-150 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-border-focus-ring",
              active
                ? "bg-accent-50 text-accent-700"
                : "text-text-secondary hover:bg-background-secondary-default hover:text-text-primary",
            )}
          >
            <span>{opt.label}</span>
            {opt.count !== undefined && (
              <span
                className={cx(
                  "rounded-full px-1.5 py-0.2 font-mono text-[10px] font-bold",
                  active ? "bg-accent-200/70 text-accent-700" : "bg-background-secondary-default text-text-tertiary",
                )}
              >
                {opt.count}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}

export const BoardStatCard: React.FC<{
  label: string;
  value: string | number;
  icon: React.ReactNode;
  tone?: "neutral" | "accent" | "success" | "danger";
}> = ({ label, value, icon, tone = "neutral" }) => {
  const toneCls = {
    neutral: "bg-background-secondary-default text-text-secondary",
    accent: "bg-accent-50 text-accent-700",
    success: "bg-emerald-50 text-emerald-700",
    danger: "bg-rose-50 text-rose-700",
  }[tone];
  return (
    <div className="flex items-center justify-between rounded-2xl border border-border-button-default bg-background-primary-default p-3.5 shadow-xs">
      <div className="space-y-0.5">
        <p className="text-[11px] font-medium text-text-tertiary">{label}</p>
        <p className="font-mono text-xl font-extrabold text-text-primary">{value}</p>
      </div>
      <div className={cx("flex h-10 w-10 items-center justify-center rounded-xl", toneCls)}>{icon}</div>
    </div>
  );
};

export const BoardEmptyState: React.FC<{
  icon: React.ReactNode;
  title: string;
  description: string;
  action?: React.ReactNode;
}> = ({ icon, title, description, action }) => (
  <div className="flex flex-col items-center justify-center gap-3 rounded-3xl border border-border-button-default bg-background-primary-default px-6 py-14 text-center shadow-xs">
    <div className="flex h-12 w-12 items-center justify-center rounded-2xl bg-accent-50 text-accent-600">{icon}</div>
    <div className="space-y-1">
      <h3 className="text-sm font-bold text-text-primary">{title}</h3>
      <p className="max-w-sm text-xs text-text-tertiary">{description}</p>
    </div>
    {action}
  </div>
);
