import { useEffect, useState, useSyncExternalStore } from 'react';
import type { CatalogMod } from '../../shared/mods.ts';
import { paintPreview, PREVIEW_PLANES, PREVIEW_SIZE } from '../../shared/mod-previews.ts';
import { language } from '../i18n/index.ts';
import { ModMark } from './ModLogo.tsx';

const NAMES = PREVIEW_PLANES.flat();
const { width, height } = PREVIEW_SIZE;

function onRestyle(changed: () => void) {
  const style = new MutationObserver(changed);
  style.observe(document.documentElement, { attributes: true, attributeFilter: ['style', 'data-window-style', 'data-scheme'] });
  return () => style.disconnect();
}
function colorsNow() {
  const style = getComputedStyle(document.documentElement);
  return NAMES.map((name) => style.getPropertyValue(name).trim()).join('|');
}

function penOf(wide: number, high: number) {
  const canvas = Object.assign(document.createElement('canvas'), { width: wide, height: high });
  return canvas.getContext('2d', { willReadFrequently: true })!;
}
function channelsOf(colors: string) {
  const pen = penOf(1, 1);
  return colors.split('|').map((color) => {
    pen.fillStyle = color;
    pen.fillRect(0, 0, 1, 1);
    const [red, green, blue] = pen.getImageData(0, 0, 1, 1).data;
    return [red!, green!, blue!] as const;
  });
}

async function paint(address: string, colors: string) {
  const planes = new Image();
  planes.src = address;
  await planes.decode();
  const read = penOf(width, height * PREVIEW_PLANES.length);
  read.drawImage(planes, 0, 0);
  const drawn = penOf(width, height);
  drawn.putImageData(new ImageData(paintPreview(read.getImageData(0, 0, read.canvas.width, read.canvas.height).data, channelsOf(colors)), width, height), 0, 0);
  const picture = await new Promise<Blob | null>((done) => { drawn.canvas.toBlob(done); });
  if (!picture) throw new Error(address);
  return URL.createObjectURL(picture);
}

/** The last one painted of each picture: many cards show the same. */
const painted = new Map<string, { colors: string; picture: Promise<string> }>();
function pictureOf(address: string, colors: string) {
  const known = painted.get(address);
  if (known?.colors === colors) return known.picture;
  const picture = paint(address, colors);
  painted.set(address, { colors, picture });
  void known?.picture.then((old) => picture.finally(() => setTimeout(() => URL.revokeObjectURL(old), 10_000)), () => {});
  picture.catch(() => { if (painted.get(address)?.picture === picture) painted.delete(address); });
  return picture;
}

/** What a mod of the catalogue looks like, in the colours of the style in use; its mark when its picture is missing. */
export function ModPicture({ entry }: { entry: CatalogMod }) {
  const address = `/mod-catalog/${entry.id}/preview.${language}.webp`;
  const colors = useSyncExternalStore(onRestyle, colorsNow);
  const [shown, setShown] = useState<string | null>(null);
  const [lost, setLost] = useState(false);
  useEffect(() => {
    let gone = false;
    pictureOf(address, colors).then((picture) => { if (!gone) { setShown(picture); setLost(false); } }, () => { if (!gone) setLost(true); });
    return () => { gone = true; };
  }, [address, colors]);
  if (lost) return <span className="cp-picture-lost"><ModMark mod={{ ...entry, catalog: entry, logo: null }} /></span>;
  return shown && <img className="cp-picture" src={shown} alt="" width={width} height={height} draggable={false} />;
}
