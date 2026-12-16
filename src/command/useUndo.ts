import { useState } from 'react';
import { emptyHistory, recorded, redone, undone } from '../state/history.ts';

const fieldIds = new WeakMap<Element, string>();
let fieldCount = 0;

function fieldGroup(): string | null {
  const element = document.activeElement;
  if (!(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement)) return null;
  let id = fieldIds.get(element);
  if (!id) {
    fieldCount += 1;
    id = String(fieldCount);
    fieldIds.set(element, id);
  }
  return id;
}

export function useUndo<T>(value: T, set: (next: T) => void) {
  const [history, setHistory] = useState(emptyHistory<T>);
  const change = (next: T) => {
    setHistory(recorded(history, value, fieldGroup(), Date.now()));
    set(next);
  };
  const undo = () => {
    const step = undone(history, value);
    if (!step) return;
    setHistory(step.history);
    set(step.value);
  };
  const redo = () => {
    const step = redone(history, value);
    if (!step) return;
    setHistory(step.history);
    set(step.value);
  };
  return { change, undo, redo, canUndo: history.past.length > 0, canRedo: history.future.length > 0 };
}
