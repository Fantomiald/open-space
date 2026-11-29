import { useCallback, useEffect, useRef, useState, type ClipboardEvent, type DragEvent } from 'react';
import type { ImageUpload } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { MAX_IMAGES, isPicture, prepareImage } from '../lib/images.ts';
import { previewOf } from '../state/files.ts';
import { useSessions } from '../state/sessions.ts';

/** A picture (sent to Claude as such), or any other file (uploaded at once, Claude gets its path: see server/uploads.ts). */
export type Attachment =
  | { id: number; kind: 'image'; name: string; preview: string; upload: ImageUpload }
  | { id: number; kind: 'file'; name: string; size: number; uploadId: string; /** a video, a PDF or a sound, to open before it goes */ preview?: string };

/** Files per message, and the size of one (as on the server, see server/uploads.ts). */
const MAX_FILES = 10;
const MAX_FILE_BYTES = 200 * 1024 * 1024;

let nextId = 0;
/** Frees a file's preview. */
const release = (item: Attachment) => { if (item.preview) URL.revokeObjectURL(item.preview); };
const fileOf = (file: File, id: number) => uploadFile(file).then((uploadId): Attachment => {
  const shown = previewOf(file.name);
  return { id, kind: 'file', name: file.name, size: file.size, uploadId, preview: shown && shown !== 'image' ? URL.createObjectURL(file) : undefined };
});
const hasFiles = (event: DragEvent) => [...event.dataTransfer.types].includes('Files');

/** Sends a file to the server (POST /upload, with the page's cookie); its upload id. */
async function uploadFile(file: File): Promise<string> {
  const response = await fetch(`/upload?name=${encodeURIComponent(file.name)}`, { method: 'POST', body: file, credentials: 'same-origin' });
  if (!response.ok) throw new Error(String(response.status));
  return ((await response.json()) as { id: string }).id;
}

/**
 * The files waiting to go with the next message: added by pasting into the field, dropping on `dropTarget`'s element,
 * or picking them. `imagesOnly`: only pictures are taken (a session on a remote machine has no folder here to give files to). `preparing`: pictures still being shrunk or files still being uploaded (the message waits for them).
 */
export function useAttachments(imagesOnly = false) {
  const picturesOnly = useRef(imagesOnly);
  picturesOnly.current = imagesOnly;
  const [items, setItems] = useState<Attachment[]>([]);
  const [preparing, setPreparing] = useState(0);
  const [dragging, setDragging] = useState(false);
  const depth = useRef(0);
  const toast = useSessions((s) => s.toast);
  const counts = useRef({ images: 0, files: 0 });
  counts.current = { images: items.filter((item) => item.kind === 'image').length, files: items.filter((item) => item.kind === 'file').length };

  const add = useCallback((files: readonly File[]) => {
    const words = t.composer.attachments;
    // numbered now, so the files stay in the order they were added whichever is ready first
    const settle = (work: Promise<Attachment>, name: string) => {
      setPreparing((value) => value + 1);
      work
        .then((item) => { if (item.kind === 'file' && picturesOnly.current) return; setItems((list) => [...list, item].sort((a, b) => a.id - b.id)); })
        .catch(() => toast('error', words.unreadable(name)))
        .finally(() => setPreparing((value) => value - 1));
    };
    const pictures = files.filter(isPicture);
    const others = imagesOnly ? [] : files.filter((file) => !isPicture(file));
    if (imagesOnly && pictures.length < files.length) toast('error', t.machines.imagesOnly);
    const pictureRoom = Math.max(0, MAX_IMAGES - counts.current.images);
    if (pictures.length > pictureRoom) toast('error', words.tooMany(MAX_IMAGES));
    for (const file of pictures.slice(0, pictureRoom)) {
      const id = ++nextId;
      // a picture the browser can't decode (a camera RAW like .dng) still goes, as a file
      const asFile = () => (imagesOnly ? Promise.reject(new Error('not a picture')) : fileOf(file, id));
      settle(prepareImage(file).then((upload): Attachment => ({ id, kind: 'image', name: file.name || words.screenshotName, preview: URL.createObjectURL(file), upload }), asFile), file.name);
    }
    const fileRoom = Math.max(0, MAX_FILES - counts.current.files);
    if (others.length > fileRoom) toast('error', words.tooManyFiles(MAX_FILES));
    for (const file of others.slice(0, fileRoom)) {
      if (file.size > MAX_FILE_BYTES) { toast('error', words.tooBig(file.name)); continue; }
      const id = ++nextId;
      settle(fileOf(file, id), file.name);
    }
  }, [toast, imagesOnly]);

  const remove = useCallback((id: number) => setItems((list) => list.filter((item) => {
    if (item.id === id) release(item);
    return item.id !== id;
  })), []);

  const clear = useCallback(() => setItems((list) => { for (const item of list) release(item); return []; }), []);
  // the previews still shown when the field goes away
  const shown = useRef(items);
  shown.current = items;
  useEffect(() => () => { for (const item of shown.current) release(item); }, []);

  /** Takes the files off and keeps the pictures (the session moved to a machine that takes pictures only), saying so when there were any. */
  const dropFiles = useCallback(() => {
    const dropped = shown.current.filter((item) => item.kind === 'file');
    if (!dropped.length) return;
    for (const item of dropped) release(item);
    setItems((list) => list.filter((item) => item.kind === 'image'));
    toast('info', t.machines.filesDropped);
  }, [toast]);

  /** Pasting a screenshot or a copied file attaches it; pasting text stays ordinary. */
  const onPaste = useCallback((event: ClipboardEvent) => {
    const files = [...event.clipboardData.files];
    if (!files.length) return;
    event.preventDefault();
    add(files);
  }, [add]);

  // the element is entered and left again for each child crossed: the depth tells when the files really left it
  const dropTarget = {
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
  };

  return {
    items,
    uploads: items.flatMap((item) => (item.kind === 'image' ? [item.upload] : [])),
    files: items.flatMap((item) => (item.kind === 'file' ? [item.uploadId] : [])),
    preparing: preparing > 0, dragging, add, remove, clear, dropFiles, onPaste, dropTarget,
  };
}

export type Attachments = ReturnType<typeof useAttachments>;
