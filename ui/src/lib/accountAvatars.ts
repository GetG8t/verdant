import { createSignal } from 'solid-js';
import type { Bridge } from './bridge';

const CUSTOM_AVATAR_PREFIX = 'verdant.avatar.';
const LAST_SKIN_PREFIX = 'verdant.accountSkin.';

export const [avatarRevision, setAvatarRevision] = createSignal(0);

export function notifyAvatarChanged() {
  setAvatarRevision((value) => value + 1);
}

function storageGet(key: string): string | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key: string, value: string) {
  try {
    if (typeof localStorage !== 'undefined') localStorage.setItem(key, value);
  } catch {
    /* storage may be unavailable or full */
  }
}

function storageRemove(key: string) {
  try {
    if (typeof localStorage !== 'undefined') localStorage.removeItem(key);
  } catch {
    /* storage may be unavailable */
  }
}

export function getCustomAvatar(accountId: string): string | null {
  return storageGet(CUSTOM_AVATAR_PREFIX + accountId);
}

export function setCustomAvatar(accountId: string, dataUrl: string) {
  storageSet(CUSTOM_AVATAR_PREFIX + accountId, dataUrl);
  notifyAvatarChanged();
}

export function clearCustomAvatar(accountId: string) {
  storageRemove(CUSTOM_AVATAR_PREFIX + accountId);
  notifyAvatarChanged();
}

export function rememberSkinForAccount(accountId: string, skinId: string) {
  storageSet(LAST_SKIN_PREFIX + accountId, skinId);
  notifyAvatarChanged();
}

export function getRememberedSkinId(accountId: string): string | null {
  return storageGet(LAST_SKIN_PREFIX + accountId);
}

function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(reader.error ?? new Error('Could not read the image'));
    reader.onload = () => resolve(String(reader.result));
    reader.readAsDataURL(file);
  });
}

/** Reads an uploaded image, center-crops it to a square and keeps it small enough for localStorage. */
export async function fileToAvatarDataUrl(file: File): Promise<string> {
  if (!file.type.startsWith('image/')) throw new Error('Choose an image file.');
  if (file.size > 4 * 1024 * 1024) throw new Error('Choose an image up to 4 MB.');
  if (typeof document === 'undefined' || typeof createImageBitmap !== 'function') {
    return readFileAsDataUrl(file);
  }
  const bitmap = await createImageBitmap(file);
  try {
    const side = Math.min(bitmap.width, bitmap.height);
    const sx = Math.floor((bitmap.width - side) / 2);
    const sy = Math.floor((bitmap.height - side) / 2);
    const canvas = document.createElement('canvas');
    canvas.width = 256;
    canvas.height = 256;
    const ctx = canvas.getContext('2d');
    if (!ctx) return readFileAsDataUrl(file);
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(bitmap, sx, sy, side, side, 0, 0, 256, 256);
    return canvas.toDataURL('image/png');
  } finally {
    bitmap.close?.();
  }
}

/** Renders the Minecraft head (with the hat overlay) from a skin PNG as an avatar data URL. */
export async function skinFaceDataUrl(bytes: Uint8Array): Promise<string | null> {
  if (typeof document === 'undefined' || typeof createImageBitmap !== 'function') return null;
  const blob = new Blob([bytes as unknown as BlobPart], { type: 'image/png' });
  const bitmap = await createImageBitmap(blob);
  try {
    if (bitmap.width < 16 || bitmap.height < 16) return null;
    const canvas = document.createElement('canvas');
    canvas.width = 64;
    canvas.height = 64;
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, 64, 64);
    ctx.drawImage(bitmap, 8, 8, 8, 8, 0, 0, 64, 64);
    if (bitmap.width >= 48 && bitmap.height >= 16) {
      ctx.drawImage(bitmap, 40, 8, 8, 8, 0, 0, 64, 64);
    }
    return canvas.toDataURL('image/png');
  } finally {
    bitmap.close?.();
  }
}

const skinFaceCache = new Map<string, Promise<string | null>>();

function cachedSkinFace(bridge: Bridge, skinId: string): Promise<string | null> {
  const cached = skinFaceCache.get(skinId);
  if (cached) return cached;
  const promise = (async () => {
    try {
      const arr = await bridge.get_skin_png(skinId);
      return await skinFaceDataUrl(new Uint8Array(arr));
    } catch {
      return null;
    }
  })();
  skinFaceCache.set(skinId, promise);
  return promise;
}

export async function resolveAccountAvatar(
  bridge: Bridge,
  accountId: string,
  fallbackSkinId?: string | null,
): Promise<string | null> {
  const custom = getCustomAvatar(accountId);
  if (custom) return custom;
  const skinId = getRememberedSkinId(accountId) ?? fallbackSkinId ?? null;
  if (!skinId) return null;
  return cachedSkinFace(bridge, skinId);
}
