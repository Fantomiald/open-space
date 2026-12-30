import { type ComponentProps, type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from 'react';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { PreviewIcon, UnwatchIcon } from './Icons.tsx';

const isPressKey = (event: KeyboardEvent) => event.key === ' ' || event.key === 'Enter';

export function SecretValue({ name, ...input }: { name: string } & Omit<ComponentProps<'input'>, 'type' | 'name'>) {
  const words = t.composer.secrets;
  const [shown, setShown] = useState(false);
  const held = useRef(false);
  const visible = shown && !!input.value;
  const hide = () => setShown(false);
  useEffect(() => {
    if (!shown) return;
    const left = () => setShown(false);
    window.addEventListener('blur', left);
    document.addEventListener('visibilitychange', left);
    return () => {
      window.removeEventListener('blur', left);
      document.removeEventListener('visibilitychange', left);
    };
  }, [shown]);
  const press = (event: PointerEvent) => {
    held.current = event.pointerType !== 'touch';
    if (held.current && event.button === 0) setShown(true);
  };
  const release = (event: PointerEvent) => { if (event.pointerType !== 'touch') hide(); };
  return (
    <span className="cp-secrets__value">
      <input {...input} type={visible ? 'text' : 'password'} autoComplete="new-password" autoCapitalize="off" autoCorrect="off" spellCheck={false} />
      {!!input.value && (
        <Tooltip text={words.peek}>
          <button
            type="button" className="cp-icon-button" data-size="small" aria-label={words.peekAt(name)} aria-pressed={visible}
            onMouseDown={(event) => event.preventDefault()} onContextMenu={(event) => event.preventDefault()}
            onPointerDown={press} onPointerUp={release} onPointerLeave={release} onPointerCancel={hide}
            onKeyDown={(event) => { if (isPressKey(event)) { event.preventDefault(); setShown(true); } }}
            onKeyUp={(event) => { if (isPressKey(event)) { event.preventDefault(); hide(); } }}
            onBlur={hide}
            onClick={() => { if (!held.current) setShown(!shown); held.current = false; }}
          >
            {visible ? <UnwatchIcon /> : <PreviewIcon />}
          </button>
        </Tooltip>
      )}
    </span>
  );
}
