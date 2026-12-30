import { createSignal } from 'solid-js';
import type { Bridge } from './bridge';
import { errorMessage } from './bridge';
import type { UpdateInfo } from './types';

export const [updateInfo, setUpdateInfo] = createSignal<UpdateInfo | null>(null);
export const [updateChecking, setUpdateChecking] = createSignal(false);
export const [updateInstalling, setUpdateInstalling] = createSignal(false);
export const [updateError, setUpdateError] = createSignal<string | null>(null);

let checked = false;

export async function checkForUpdates(bridge: Bridge, force = false): Promise<UpdateInfo | null> {
  if (!force && checked) return updateInfo();
  checked = true;
  setUpdateChecking(true);
  setUpdateError(null);
  try {
    const info = await bridge.check_for_update();
    setUpdateInfo(info);
    return info;
  } catch (err) {
    if (force) setUpdateError(errorMessage(err));
    return null;
  } finally {
    setUpdateChecking(false);
  }
}

export async function installAvailableUpdate(bridge: Bridge): Promise<void> {
  setUpdateInstalling(true);
  setUpdateError(null);
  try {
    await bridge.install_update();
  } catch (err) {
    const message = errorMessage(err);
    setUpdateError(message);
    throw err;
  } finally {
    setUpdateInstalling(false);
  }
}

export function resetUpdateStateForTests(): void {
  checked = false;
  setUpdateInfo(null);
  setUpdateChecking(false);
  setUpdateInstalling(false);
  setUpdateError(null);
}
