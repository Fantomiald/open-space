import { useCallback, useEffect, useMemo, useRef, useState, type ClipboardEvent, type DragEvent } from 'react';
import type { ImageUpload } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { MAX_IMAGES, isPicture, prepareImage } from '../lib/images.ts';
import { previewOf } from '../state/files.ts';
import { machineOf, uploadUrl } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';

/** A picture (sent to Claude as such), or any other file (uploaded at once, Claude gets its path: see server/uploads.ts). */
export type Attachment =
  | { id: number; kind: 'image'; name: string; preview: string; upload: ImageUpload }
  | { id: number; kind: 'file'; name: string; size: number; uploadId: string; /** a video, a PDF or a sound, to open before it goes */ preview?: string; /** the file itself and the machine that has it (none: this computer): sent again when the session is for another */ file: File; on?: string };

/** Files per message, and the size of one (as on the server, see server/uploads.ts). */
const MAX_FILES = 10;
const MAX_FILE_BYTES = 200 * 1024 * 1024;

let nextId = 0;
/** Frees a file's preview. */
const release = (item: Attachment) => { if (item.preview) URL.revokeObjectURL(item.preview); };
const fileOf = (file: File, id: number, on?: string) => uploadFile(file, on).then((uploadId): Attachment => {
  const shown = previewOf(file.name);
  return { id, kind: 'file', name: file.name, size: file.size, uploadId, preview: shown && shown !== 'image' ? URL.createObjectURL(file) : undefined, file, on };
});
/** Why a file did not get to the computer of its session. */
const notTaken = (name: string, machine?: string) => (machine
  ? t.composer.attachments.notSent(name, useSessions.getState().machines[machine]?.name ?? machine)
  : t.composer.attachments.unreadable(name));
const hasFiles = (event: DragEvent) => [...event.dataTransfer.types].includes('Files');

/** Sends a file to the computer of its session (POST /upload, through this computer for a machine), with the page's cookie; its upload id. */
export async function uploadFile(file: File, machine?: string): Promise<string> {
  const response = await fetch(uploadUrl(file.name, machine), { method: 'POST', body: file, credentials: 'same-origin' });
  if (!response.ok) throw new Error(String(response.status));
  return ((await response.json()) as { id: string }).id;
}

/**
 * The files waiting to go with the next message: added by pasting into the field, dropping on `dropTarget`'s element,
 * or picking them. `preparing`: pictures still being shrunk or files still being uploaded (the message waits for them).
 */
const kept = new Map<string, Attachment[]>();
/** the fields on screen, by key: a file still on its way when its session left the screen finds the one that shows it again */
const fields = new Map<string, (item: Attachment) => void>();

function arrived(key: string, item: Attachment) {
  const field = fields.get(key);
  if (field) field(item);
  else kept.set(key, [...(kept.get(key) ?? []), item]);
}

/** `machine`: the one the message is for (that of the session `key` names, else the one picked in the launcher). */
export function useAttachments(key?: string, machine = machineOf(key ?? '') ?? undefined) {
  const [items, setItems] = useState<Attachment[]>(() => (key && kept.get(key)) || []);
  const [preparing, setPreparing] = useState(0);
  const [dragging, setDragging] = useState(false);
  const depth = useRef(0);
  const toast = useSessions((s) => s.toast);
  const counts = useRef({ images: 0, files: 0 });
  counts.current = { images: items.filter((item) => item.kind === 'image').length, files: items.filter((item) => item.kind === 'file').length };

  const place = useCallback((item: Attachment) => setItems((list) => [...list, item].sort((a, b) => a.id - b.id)), []);
  useEffect(() => {
    if (!key) return;
    fields.set(key, place);
    return () => { if (fields.get(key) === place) fields.delete(key); };
  }, [key, place]);

  const add = useCallback((files: readonly File[]) => {
    if (key) useSessions.getState().keepTab(key);
    const words = t.composer.attachments;
    // numbered now, so the files stay in the order they were added whichever is ready first
    const settle = (work: Promise<Attachment>, name: string) => {
      setPreparing((value) => value + 1);
      work
        .then((item) => (key ? arrived(key, item) : place(item)))
        .catch(() => toast('error', notTaken(name, machine)))
        .finally(() => setPreparing((value) => value - 1));
    };
    const pictures = files.filter(isPicture);
    const others = files.filter((file) => !isPicture(file));
    const pictureRoom = Math.max(0, MAX_IMAGES - counts.current.images);
    if (pictures.length > pictureRoom) toast('error', words.tooMany(MAX_IMAGES));
    for (const file of pictures.slice(0, pictureRoom)) {
      const id = ++nextId;
      // a picture the browser can't decode (a camera RAW like .dng) still goes, as a file
      const asFile = () => fileOf(file, id, machine);
      settle(prepareImage(file).then((upload): Attachment => ({ id, kind: 'image', name: file.name || words.screenshotName, preview: URL.createObjectURL(file), upload }), asFile), file.name);
    }
    const fileRoom = Math.max(0, MAX_FILES - counts.current.files);
    if (others.length > fileRoom) toast('error', words.tooManyFiles(MAX_FILES));
    for (const file of others.slice(0, fileRoom)) {
      if (file.size > MAX_FILE_BYTES) { toast('error', words.tooBig(file.name)); continue; }
      const id = ++nextId;
      settle(fileOf(file, id, machine), file.name);
    }
  }, [toast, machine, key, place]);

  // the computer picked changed: what another one has is sent to this one, and the message waits for it
  const elsewhere = items.filter((item): item is Extract<Attachment, { kind: 'file' }> => item.kind === 'file' && item.on !== machine);
  const moving = elsewhere.map((item) => item.id).join();
  const reachable = useSessions((s) => !machine || s.machines[machine]?.state === 'online');
  const sending = useRef(new Set<string>());
  // biome-ignore lint/correctness/useExhaustiveDependencies: `moving` says which files, so that one that failed is not sent again until the computer or its link changes
  useEffect(() => {
    if (!reachable) return;
    for (const item of elsewhere) {
      const going = `${item.id} ${machine ?? ''}`;
      if (sending.current.has(going)) continue;
      sending.current.add(going);
      uploadFile(item.file, machine)
        .then((uploadId) => setItems((list) => list.map((each) => (each.id === item.id ? { ...item, uploadId, on: machine } : each))))
        .catch(() => toast('error', notTaken(item.name, machine)))
        .finally(() => sending.current.delete(going));
    }
  }, [moving, machine, reachable, toast]);

  const remove = useCallback((id: number) => setItems((list) => list.filter((item) => {
    if (item.id === id) release(item);
    return item.id !== id;
  })), []);

  const clear = useCallback(() => setItems((list) => { for (const item of list) release(item); return []; }), []);
  /** Takes out what left with a message, even once the field that sent it is gone. */
  const drop = useCallback((ids: readonly number[]) => {
    const stays = (item: Attachment) => !ids.includes(item.id);
    if (key) kept.set(key, (kept.get(key) ?? []).filter(stays));
    setItems((list) => {
      for (const item of list.filter((each) => !stays(each))) release(item);
      return list.filter(stays);
    });
  }, [key]);
  // the previews still shown when the field goes away
  const shown = useRef(items);
  shown.current = items;
  useEffect(() => {
    if (!key) return;
    if (items.length) kept.set(key, items);
    else kept.delete(key);
  }, [key, items]);
  useEffect(() => () => { if (!key) for (const item of shown.current) release(item); }, [key]);

  /** Pasting a screenshot or a copied file attaches it; pasting text stays ordinary. */
  const onPaste = useCallback((event: ClipboardEvent) => {
    const files = [...event.clipboardData.files];
    if (!files.length) return;
    event.preventDefault();
    add(files);
  }, [add]);

  // the element is entered and left again for each child crossed: the depth tells when the files really left it
  const dropTarget = useMemo(() => ({
    onDragEnter: (event: DragEvent) => { if (!hasFiles(event)) return; event.preventDefault(); depth.current++; setDragging(true); },
    onDragOver: (event: DragEvent) => { if (hasFiles(event)) { event.preventDefault(); event.dataTransfer.dropEffect = 'copy'; } },
    onDragLeave: (event: DragEvent) => { if (!hasFiles(event)) return; depth.current = Math.max(0, depth.current - 1); if (!depth.current) setDragging(false); },
    onDrop: (event: DragEvent) => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      depth.current = 0;
      setDragging(false);
      add([...event.dataTransfer.files]);
    },
  }), [add]);

  return useMemo(() => ({
    items,
    uploads: items.flatMap((item) => (item.kind === 'image' ? [item.upload] : [])),
    files: items.flatMap((item) => (item.kind === 'file' && item.on === machine ? [item.uploadId] : [])),
    preparing: preparing > 0 || elsewhere.length > 0, dragging, add, remove, clear, drop, onPaste, dropTarget,
  }), [items, machine, preparing, elsewhere.length, dragging, add, remove, clear, drop, onPaste, dropTarget]);
}

export type Attachments = ReturnType<typeof useAttachments>;
