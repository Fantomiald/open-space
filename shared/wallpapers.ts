export const WALLPAPERS = ['eclipse', 'ember', 'dots', 'halo', 'haze'] as const;
export const WALLPAPER_VERSIONS = ['auto', 'light', 'dark'] as const;
export type WallpaperVersion = (typeof WALLPAPER_VERSIONS)[number];
export interface SavedWallpaper { id: string; name: string }

export const MAX_WALLPAPERS = 12;
export const MAX_WALLPAPER_NAME = 40;
export const MAX_WALLPAPER_BYTES = 30 * 1024 * 1024;
export const FIRST_OPACITY = 60;

export const isBuiltInWallpaper = (id: string): id is (typeof WALLPAPERS)[number] => (WALLPAPERS as readonly string[]).includes(id);
export const wallpaperName = (file: string) => file.replace(/\.[^.]+$/, '').replace(/\s+/g, ' ').trim().slice(0, MAX_WALLPAPER_NAME);

export function wallpaperPath(id: string, version: WallpaperVersion, darkTheme: boolean, small = false): string {
  if (!isBuiltInWallpaper(id)) return `/wallpapers/${id}`;
  return `/backdrops/${id}-${version === 'auto' ? (darkTheme ? 'dark' : 'light') : version}${small ? '-small' : ''}.webp`;
}
