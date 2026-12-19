import React from "react";
import { Select, SelectItem, type SelectSize } from "@/components/base/select/select";

export interface FormSelectOption {
  value: string;
  label: string;
  disabled?: boolean;
}

interface FormSelectProps {
  label?: React.ReactNode;
  value: string;
  onChange: (value: string) => void;
  options: FormSelectOption[];
  placeholder?: string;
  size?: SelectSize;
  disabled?: boolean;
  className?: string;
  triggerClassName?: string;
  "aria-label"?: string;
  "data-testid"?: string;
}

const EMPTY_SENTINEL = "__CLIPFLOW_EMPTY__";

function toKey(value: string): string {
  return value === "" ? EMPTY_SENTINEL : value;
}

function fromKey(key: string): string {
  return key === EMPTY_SENTINEL ? "" : key;
}

/**
 * Form-friendly wrapper over BoardUI's React Aria `Select` + `SelectItem`.
 * Handles empty-string option values cleanly and guarantees crisp Light/Dark + RTL rendering.
 */
export const FormSelect: React.FC<FormSelectProps> = ({
  label,
  value,
  onChange,
  options,
  placeholder,
  size = "md",
  disabled = false,
  className,
  triggerClassName,
  "aria-label": ariaLabel,
  "data-testid": dataTestId,
}) => {
  const mappedOptions = options.map((opt) => ({
    ...opt,
    key: toKey(opt.value),
  }));
  const selectedKey = mappedOptions.some((o) => o.value === value)
    ? toKey(value)
    : mappedOptions[0]?.key ?? null;

  return (
    <Select
      label={label}
      aria-label={!label ? ariaLabel : undefined}
      placeholder={placeholder}
      size={size}
      isDisabled={disabled}
      selectedKey={selectedKey}
      onSelectionChange={(key) => {
        if (key != null) onChange(fromKey(String(key)));
      }}
      data-testid={dataTestId}
      data-value={value}
      className={className}
      triggerClassName={triggerClassName}
    >
      {mappedOptions.map((opt) => (
        <SelectItem
          key={opt.key}
          id={opt.key}
          textValue={opt.label}
          isDisabled={opt.disabled}
        >
          <span className="truncate">{opt.label}</span>
        </SelectItem>
      ))}
    </Select>
  );
};
