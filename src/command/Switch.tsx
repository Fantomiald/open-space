/** An on/off switch, for a setting that applies at once. `label`: what it turns on, read out (the row shows it); `disabled`: fixed by another setting. */
export function Switch({ checked, onChange, label, id, disabled }: { checked: boolean; onChange: (checked: boolean) => void; label: string; id?: string; disabled?: boolean }) {
  return (
    <button type="button" role="switch" id={id} className="cp-switch" aria-checked={checked} aria-label={label} disabled={disabled} onClick={() => onChange(!checked)}>
      <span className="cp-switch__thumb" aria-hidden="true" />
    </button>
  );
}
