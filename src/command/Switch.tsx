import type { ComponentPropsWithRef } from 'react';

/** An on/off switch, for a setting that applies at once. `label`: what it turns on, read out (the row shows it); `disabled`: fixed by another setting. */
export function Switch({ checked, onChange, label, onClick, ...button }: { checked: boolean; onChange: (checked: boolean) => void; label: string } & Omit<ComponentPropsWithRef<'button'>, 'onChange'>) {
  return (
    <button {...button} type="button" role="switch" className="cp-switch" aria-checked={checked} aria-label={label} onClick={(event) => { onClick?.(event); onChange(!checked); }}>
      <span className="cp-switch__thumb" aria-hidden="true" />
    </button>
  );
}
