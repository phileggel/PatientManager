interface CheckboxProps {
  /** Its label, `htmlFor` this id, is the caller's. */
  id: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
  /** The ids that name it together, when its label alone does not tell it from another. */
  labelledBy?: string;
}

/** A checkbox of a list's row. */
export function Checkbox({ id, checked, onChange, disabled, labelledBy }: CheckboxProps) {
  return (
    <input
      id={id}
      type="checkbox"
      aria-labelledby={labelledBy}
      className="w-4 h-4 align-middle"
      checked={checked}
      disabled={disabled}
      onChange={(e) => onChange(e.target.checked)}
    />
  );
}
