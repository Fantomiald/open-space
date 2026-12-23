import { isLogoPicture, LOGO_SIDE } from '../../shared/tool-logos.ts';

export async function logoPicture(file: Blob): Promise<string | null> {
  const address = URL.createObjectURL(file);
  try {
    const image = new Image();
    image.src = address;
    await image.decode();
    const width = image.naturalWidth || LOGO_SIDE, height = image.naturalHeight || LOGO_SIDE;
    const scale = LOGO_SIDE / Math.max(width, height);
    const canvas = document.createElement('canvas');
    canvas.width = canvas.height = LOGO_SIDE;
    const drawing = canvas.getContext('2d')!;
    drawing.imageSmoothingQuality = 'high';
    drawing.drawImage(image, (LOGO_SIDE - width * scale) / 2, (LOGO_SIDE - height * scale) / 2, width * scale, height * scale);
    const picture = canvas.toDataURL('image/png');
    return isLogoPicture(picture) ? picture : null;
  } catch {
    return null;
  } finally {
    URL.revokeObjectURL(address);
  }
}
