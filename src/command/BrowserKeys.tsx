import { useEffect, useImperativeHandle, useRef, type FocusEvent, type FormEvent, type KeyboardEvent, type Ref } from 'react';
import type { BrowserState } from '../../shared/browser.ts';
import { KEYS_GUARD, typedSince } from '../state/browser.ts';

export interface KeysHandle { open: () => void }

const isKeysField = (element: Element | null): element is HTMLInputElement => element instanceof HTMLInputElement && element.matches('.cp-browser__keys');
export const typesInBrowser = () => isKeysField(document.activeElement);
export const closePhoneKeyboard = () => { if (isKeysField(document.activeElement)) document.activeElement.blur(); };

const put = (field: HTMLInputElement) => { field.value = KEYS_GUARD; field.setSelectionRange(1, 1); };

export function BrowserKeys({ ref, browser, onPress, onText, onOpen }: { ref: Ref<KeysHandle>; browser: BrowserState | undefined; onPress: (key: string) => void; onText: (text: string) => void; onOpen: (open: boolean) => void }) {
  const text = useRef<HTMLInputElement>(null);
  const password = useRef<HTMLInputElement>(null);
  const known = useRef(KEYS_GUARD);
  const wanted = () => (browser?.password ? password : text).current;

  const start = (field: HTMLInputElement | null) => {
    if (!field) return;
    field.focus({ preventScroll: true });
    put(field);
    known.current = KEYS_GUARD;
  };
  const reopening = useRef(false);
  const open = () => {
    reopening.current = true;
    closePhoneKeyboard();
    reopening.current = false;
    start(wanted());
  };
  useImperativeHandle(ref, () => ({ open }));

  const answer = browser?.typingChecks ?? browser;
  const answered = useRef(answer);
  useEffect(() => {
    if (answered.current === answer) return;
    answered.current = answer;
    const field = [text.current, password.current].find((each) => each === document.activeElement);
    if (!field) return;
    if (!browser?.typing) field.blur();
    else if (field !== wanted()) start(wanted());
  });

  const edited = (event: FormEvent<HTMLInputElement>) => {
    const field = event.currentTarget;
    if (field !== document.activeElement) { field.value = ''; return; }
    const { erased, text: typed } = typedSince(known.current, field.value);
    for (let count = 0; count < erased; count++) onPress('Backspace');
    if (typed.length === 1) onPress(typed);
    else if (typed) onText(typed);
    if (field.value) known.current = field.value;
    else start(field);
  };
  const pressed = (event: KeyboardEvent<HTMLInputElement>) => {
    const { key, ctrlKey, metaKey, nativeEvent } = event;
    const writes = [...key].length === 1 && !ctrlKey && !metaKey;
    if (writes || nativeEvent.isComposing || ['Backspace', 'Dead', 'Process', 'Unidentified'].includes(key)) event.stopPropagation();
    else if (event.type === 'keydown') start(event.currentTarget);
  };
  const common = {
    className: 'cp-browser__keys', tabIndex: -1, 'aria-hidden': true, autoCapitalize: 'off', autoCorrect: 'off', spellCheck: false,
    onInput: edited, onKeyDown: pressed, onKeyUp: pressed, onFocus: () => onOpen(true),
    onBlur: (event: FocusEvent<HTMLInputElement>) => { event.currentTarget.value = ''; if (!reopening.current && event.relatedTarget !== text.current && event.relatedTarget !== password.current) onOpen(false); },
  } as const;
  return (
    <>
      <input ref={text} type="text" autoComplete="username" {...common} />
      <input ref={password} type="password" autoComplete="current-password" {...common} />
    </>
  );
}
