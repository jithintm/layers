import { Select } from "@/registry/components/select/select";

interface Props {
  label: string;
  value: string;
  placeholder?: string;
  className?: string;
  options: { value: string; label: string }[];
  onChange(value: string): void;
}

export function Pick({ label, value, placeholder, className, options, onChange }: Props) {
  return (
    <div className={`pick ${className ?? ""}`}>
      <Select label={label} value={value} placeholder={placeholder} options={options} onValueChange={onChange} />
    </div>
  );
}
