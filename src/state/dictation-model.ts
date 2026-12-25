import { create } from 'zustand';
import type { DictationModel } from '../../shared/dictation.ts';

const POLL_MS = 500;

export const useDictationModel = create<{ model: DictationModel | null }>(() => ({ model: null }));

export const megabytes = (bytes: number) => Math.round(bytes / 1_000_000);

let polling = 0;

async function ask(method: 'GET' | 'POST' | 'DELETE'): Promise<DictationModel | null> {
  try {
    const response = await fetch('/dictation/model', { method, credentials: 'same-origin' });
    if (!response.ok) return null;
    const model = (await response.json()) as DictationModel;
    useDictationModel.setState({ model });
    window.clearTimeout(polling);
    if (model.state === 'installing') polling = window.setTimeout(readModel, POLL_MS);
    return model;
  } catch {
    if (useDictationModel.getState().model?.state === 'installing') polling = window.setTimeout(readModel, POLL_MS);
    return null;
  }
}

export const readModel = () => ask('GET');
export const installModel = () => { void ask('POST'); };
export const cancelInstall = () => { void ask('DELETE').then(readModel); };
export const forgetModel = () => { useDictationModel.setState({ model: null }); return readModel(); };
export const warmModel = () => { void fetch('/dictation/warm', { method: 'POST', credentials: 'same-origin' }).catch(() => {}); };
