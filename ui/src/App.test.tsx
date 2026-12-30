import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@solidjs/testing-library';
import App from './App';
import { getBridge, resetBridgeForTests } from './lib/bridge';
import { resetUpdateStateForTests } from './lib/updates';

describe('App shell with the mock bridge', () => {
  beforeEach(() => {
    window.location.hash = '';
    try {
      window.localStorage?.clear();
    } catch {
      /* jsdom without a storage origin */
    }
    resetBridgeForTests();
    resetUpdateStateForTests();
  });

  afterEach(() => {
    resetBridgeForTests();
  });

  it('boots into the library and lists demo instances', async () => {
    render(() => <App />);
    // Sidebar navigation is present immediately; the library appears after bootstrap.
    expect(screen.getByRole('button', { name: /Verdant home/i })).toBeTruthy();
    expect(await screen.findByText('Cozy Fabric', {}, { timeout: 4000 })).toBeTruthy();
    expect(screen.getByText('Skyblock Studio')).toBeTruthy();
    expect(screen.getByText('Old Faithful')).toBeTruthy();
    // Accounts are surfaced both in the sidebar and the job tray is initially hidden.
    expect(screen.getAllByText('VerdantAlex').length).toBeGreaterThan(0);
  });

  it('opens the create-instance dialog from the library toolbar', async () => {
    render(() => <App />);
    const newButtons = await screen.findAllByRole('button', { name: /New instance/i }, { timeout: 4000 });
    fireEvent.click(newButtons[0]);
    const dialog = await screen.findByRole('dialog', { name: /New instance/i });
    expect(dialog).toBeTruthy();
    expect(screen.getByLabelText('Name')).toBeTruthy();
    expect(screen.getByLabelText('Minecraft version')).toBeTruthy();
    expect(screen.getByLabelText('Mod loader')).toBeTruthy();
    expect(dialog.querySelectorAll('.avatar-choice').length).toBeGreaterThan(0);
    expect(dialog.querySelector('.avatar-choice.is-selected')).toBeTruthy();
  });

  it('shows screenshots from every instance with a labelled caption', async () => {
    window.location.hash = '#/screenshots';
    render(() => <App />);
    const cards = await screen.findAllByRole('button', { name: /Open screenshot/i }, { timeout: 4000 });
    expect(cards.length).toBeGreaterThan(0);
    expect(screen.getByRole('heading', { name: 'Screenshots' })).toBeTruthy();
    expect(cards[0].getAttribute('title')).toMatch(/·/);

    const tile = cards[0].closest('li')!;
    fireEvent.click(within(tile).getByRole('button', { name: /Delete screenshot/i }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Delete screenshot?' }));
    fireEvent.click(dialog.getByRole('button', { name: 'Delete permanently' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Delete screenshot?' })).toBeNull();
      expect(screen.getAllByRole('button', { name: /Open screenshot/i }).length).toBeLessThan(cards.length);
    });
  });

  it('selects compatible versions from the pickers and creates an install job', async () => {
    render(() => <App />);
    fireEvent.click((await screen.findAllByRole('button', { name: /New instance/i }))[0]);
    const dialog = within(await screen.findByRole('dialog', { name: 'New instance' }));
    fireEvent.input(dialog.getByLabelText('Name'), { target: { value: 'Picker instance' } });
    const minecraft = dialog.getByLabelText('Minecraft version');
    await waitFor(() => expect(minecraft.textContent).toContain('1.21.1'));
    fireEvent.click(minecraft);
    fireEvent.input(dialog.getByLabelText('Filter versions'), { target: { value: '1.20' } });
    fireEvent.click(dialog.getByRole('button', { name: '1.20.1' }));
    fireEvent.click(dialog.getByLabelText('Mod loader'));
    fireEvent.click(await dialog.findByRole('button', { name: 'Forge' }));
    const forge = dialog.getByLabelText('Forge version');
    await waitFor(() => expect(forge.textContent).toContain('47.3.0'));
    fireEvent.click(forge);
    fireEvent.click(dialog.getByRole('button', { name: '47.2.0' }));
    fireEvent.click(dialog.getByRole('button', { name: 'Create & install' }));
    await screen.findByRole('region', { name: 'Background jobs' });
    const bridge = await getBridge();
    expect((await bridge.list_instances()).find((instance) => instance.name === 'Picker instance')).toMatchObject({
      mc_version: '1.20.1', loader: 'forge', loader_version: '47.2.0',
    });
  });

  it('adds a local modpack from the library Add pack button', async () => {
    render(() => <App />);
    const addPack = await screen.findByRole('button', { name: /Add pack/i }, { timeout: 4000 });
    fireEvent.click(addPack);
    expect(await screen.findByText('Cozy Pack', {}, { timeout: 4000 })).toBeTruthy();
  });

  it('installs a modpack in one click and keeps the tray hidden while it runs', async () => {
    window.location.hash = '#/browse';
    render(() => <App />);
    fireEvent.click(await screen.findByRole('tab', { name: 'Modpacks' }));
    const row = (await screen.findByRole('button', { name: 'Fabulously Optimized' })).closest('article')!;
    fireEvent.click(within(row).getByRole('button', { name: 'Install' }));
    const tray = await screen.findByRole('region', { name: 'Background jobs' });
    fireEvent.click(within(tray).getByRole('button', { name: 'Hide job list' }));
    expect(screen.queryByRole('region', { name: 'Background jobs' })).toBeNull();
    expect(screen.getAllByRole('button', { name: 'Show background jobs' }).some((button) => button.textContent?.includes('running'))).toBe(true);

    const open = await screen.findByRole('button', { name: 'Open instance' }, { timeout: 3000 });
    expect(screen.queryByRole('region', { name: 'Background jobs' })).toBeNull();
    fireEvent.click(screen.getAllByRole('button', { name: 'Show background jobs' })[0]);
    fireEvent.click(within(screen.getByRole('region', { name: 'Background jobs' })).getByRole('button', { name: 'Clear finished' }));
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Show background jobs' })).toBeNull());
    expect((await (await getBridge()).bootstrap()).jobs).toEqual([]);
    fireEvent.click(open);
    await waitFor(() => expect(window.location.hash).toMatch(/^#\/instance\/[^/]+\/content$/));
  });

  it('saves, tests and clears integration credentials in Settings', async () => {
    window.location.hash = '#/settings';
    render(() => <App />);
    expect(await screen.findByRole('heading', { name: 'Integrations' }, { timeout: 4000 })).toBeTruthy();
    // The mock boot starts with saved credentials, so both integrations read as configured.
    expect(screen.getAllByText(/Configured · /i).length).toBeGreaterThanOrEqual(2);
    // Both setup guides are available inline.
    expect(screen.getByText(/How to get a CurseForge API key/i)).toBeTruthy();
    expect(screen.getByText(/How to register your Azure app/i)).toBeTruthy();

    // CurseForge: a syntactically valid key is saved, the live test rejects it, a good key passes.
    const cfInput = screen.getByLabelText('CurseForge API key') as HTMLInputElement;
    const cfTestBtn = () => screen.getByRole('button', { name: 'Test connection' }) as HTMLButtonElement;
    fireEvent.input(cfInput, { target: { value: 'demo-invalid-key-01' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save key' }));
    await waitFor(() => {
      expect(cfInput.value).toBe('');
      expect(cfTestBtn().disabled).toBe(false);
    }, { timeout: 4000 });
    fireEvent.click(cfTestBtn());
    expect((await screen.findAllByText(/rejected the API key/i, {}, { timeout: 4000 })).length).toBeGreaterThan(0);

    fireEvent.input(cfInput, { target: { value: 'cf-good-key-0123456789' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save key' }));
    await waitFor(() => {
      expect(cfInput.value).toBe('');
      expect(cfTestBtn().disabled).toBe(false);
    }, { timeout: 4000 });
    fireEvent.click(cfTestBtn());
    expect((await screen.findAllByText(/accepted the saved API key/i, {}, { timeout: 4000 })).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole('button', { name: 'Remove saved key' }));
    expect(await screen.findByText('Key missing', {}, { timeout: 4000 })).toBeTruthy();

    // Microsoft: a malformed id is refused with a field error, a GUID is saved and verified.
    const msInput = screen.getByLabelText('Azure application (client) ID') as HTMLInputElement;
    const msTestBtn = () => screen.getByRole('button', { name: 'Test with Microsoft' }) as HTMLButtonElement;
    fireEvent.input(msInput, { target: { value: 'not-a-guid' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save client id' }));
    expect((await screen.findAllByText(/must be an Azure application \(client\) ID/i, {}, { timeout: 4000 })).length).toBeGreaterThan(0);
    expect(msInput.value).toBe('not-a-guid');

    fireEvent.input(msInput, { target: { value: '4f1c2a7e-9b3d-4d61-8a2f-0c5e7b1d9a42' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save client id' }));
    await waitFor(() => {
      expect(msInput.value).toBe('');
      expect(msTestBtn().disabled).toBe(false);
    }, { timeout: 4000 });
    fireEvent.click(msTestBtn());
    expect((await screen.findAllByText(/accepted the client id/i, {}, { timeout: 4000 })).length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole('button', { name: 'Remove saved client id' }));
    expect(await screen.findByText('Client id missing', {}, { timeout: 4000 })).toBeTruthy();
  });

  it('keeps skin and cape actions busy until the background job finishes', async () => {
    window.location.hash = '#/skins';
    render(() => <App />);

    // The Apply button must be usable even when WebGL is unavailable in the
    // test environment (the 3D preview failure must not block uploads).
    const apply = (await screen.findByRole('button', { name: 'Apply to account' }, { timeout: 4000 })) as HTMLButtonElement;
    await waitFor(() => expect(apply.disabled).toBe(false), { timeout: 4000 });
    fireEvent.click(apply);
    // While the backend job is running the button stays busy and the page
    // shows the upload status instead of an optimistic success toast.
    await waitFor(() => expect(apply.disabled).toBe(true), { timeout: 4000 });
    expect(screen.getByText(/Uploading to Minecraft Services/i)).toBeTruthy();
    const busyButton = screen.getByRole('button', { name: /Applying/i }) as HTMLButtonElement;
    expect(busyButton.disabled).toBe(true);
    // After the fixture job completes (~1.4s), the confirmation appears and
    // the button becomes usable again.
    expect(await screen.findByText(/Skin applied to VerdantAlex/i, {}, { timeout: 5000 })).toBeTruthy();
    await waitFor(() => expect((screen.getByRole('button', { name: 'Apply to account' }) as HTMLButtonElement).disabled).toBe(false), { timeout: 4000 });

    // Cape selection uses the same job tracking: Save waits for completion.
    const cherry = (await screen.findByRole('radio', { name: /Cherry Blossom/i }, { timeout: 4000 })) as HTMLButtonElement;
    fireEvent.click(cherry);
    const saveCape = screen.getByRole('button', { name: 'Save cape selection' }) as HTMLButtonElement;
    fireEvent.click(saveCape);
    await waitFor(() => expect(screen.getByRole('button', { name: /Saving cape/i })).toBeTruthy(), { timeout: 4000 });
    expect((screen.getByRole('button', { name: /Saving cape/i }) as HTMLButtonElement).disabled).toBe(true);
    expect(await screen.findByRole('button', { name: 'Cape is up to date' }, { timeout: 5000 })).toBeTruthy();
  });

  it('opens a catalog preview with a description before installing', async () => {
    window.location.hash = '#/browse';
    render(() => <App />);
    const title = await screen.findByRole('button', { name: 'Sodium' }, { timeout: 4000 });
    fireEvent.click(title);
    const dialog = await screen.findByRole('dialog', { name: 'Sodium' }, { timeout: 4000 });
    expect(await within(dialog).findByText('About this mod', {}, { timeout: 4000 })).toBeTruthy();
    expect(await screen.findByText('Lightweight and focused', {}, { timeout: 4000 })).toBeTruthy();
    const galleryItem = dialog.querySelector('.detail-gallery-item') as HTMLButtonElement | null;
    expect(galleryItem).toBeTruthy();
    fireEvent.click(galleryItem!);
    expect(await screen.findByRole('dialog', { name: 'Preview' })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Close image' }));
  });

  it('changes the avatar of a library instance', async () => {
    render(() => <App />);
    await screen.findByText('Cozy Fabric', {}, { timeout: 4000 });
    fireEvent.click(screen.getByRole('button', { name: 'Edit Cozy Fabric' }));
    const iconInput = (await screen.findByLabelText(/Instance avatar/i)) as HTMLInputElement;
    const iconUrl = 'https://cdn.modrinth.com/data/AANobbMI/icon.png';
    fireEvent.input(iconInput, { target: { value: iconUrl } });
    fireEvent.click(screen.getByRole('button', { name: 'Save changes' }));
    await waitFor(() => {
      const img = document.querySelector('.instance-icon img') as HTMLImageElement | null;
      expect(img?.getAttribute('src')).toBe(iconUrl);
    }, { timeout: 4000 });
  });

  it('renames a wardrobe skin and saves its Classic/Slim model', async () => {
    window.location.hash = '#/skins';
    render(() => <App />);
    const rename = await screen.findByRole('button', { name: 'Rename Verdant classic' }, { timeout: 4000 });
    fireEvent.click(rename);
    const input = (await screen.findByLabelText('Skin name')) as HTMLInputElement;
    fireEvent.input(input, { target: { value: 'Summer outfit' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save name' }));
    expect((await screen.findAllByText('Summer outfit', {}, { timeout: 4000 })).length).toBeGreaterThan(0);

    expect(screen.getByText('Classic · Steve')).toBeTruthy();
    fireEvent.click(screen.getByRole('tab', { name: 'Slim' }));
    expect(await screen.findByText('Slim · Alex', {}, { timeout: 4000 })).toBeTruthy();
    await waitFor(() => expect(screen.getByRole('tab', { name: 'Slim' }).getAttribute('aria-selected')).toBe('true'));
  });

  it('adds a colored tag to a wardrobe skin and searches by it', async () => {
    window.location.hash = '#/skins';
    render(() => <App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Edit tags for Verdant classic' }, { timeout: 4000 }));
    const dialog = within(await screen.findByRole('dialog', { name: 'Edit tags' }));
    fireEvent.click(dialog.getByRole('button', { name: 'Use Sky tag color' }));
    fireEvent.input(dialog.getByLabelText('Add a tag'), { target: { value: 'Winter' } });
    fireEvent.click(dialog.getByRole('button', { name: 'Add' }));
    fireEvent.click(dialog.getByRole('button', { name: 'Save tags' }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Edit tags' })).toBeNull(), { timeout: 4000 });
    const chip = await screen.findByText('Winter', {}, { timeout: 4000 });
    expect(chip.getAttribute('style')).toContain('#4fb4f6');

    fireEvent.input(screen.getByLabelText('Search local skins and tags'), { target: { value: 'winter' } });
    await waitFor(() => expect(screen.getAllByRole('listitem').length).toBe(1));
  });

  it('reorders wardrobe skins by dragging a card with pointer events', async () => {
    window.location.hash = '#/skins';
    render(() => <App />);
    await screen.findByRole('button', { name: 'Edit tags for Verdant classic' }, { timeout: 4000 });
    const cards = () => Array.from(document.querySelectorAll<HTMLElement>('.wardrobe-card'));
    const names = () => cards().map((card) => card.querySelector('.wardrobe-card-text strong')?.textContent ?? '');
    const first = cards()[0];
    const target = cards()[2];
    const original = Object.getOwnPropertyDescriptor(document, 'elementFromPoint');
    Object.defineProperty(document, 'elementFromPoint', { value: () => target, configurable: true });
    try {
      const down = new Event('pointerdown', { bubbles: true, cancelable: true });
      Object.assign(down, { button: 0, isPrimary: true, pointerId: 7, clientX: 10, clientY: 10 });
      first.dispatchEvent(down);
      const move = new Event('pointermove', { bubbles: true, cancelable: true });
      Object.assign(move, { pointerId: 7, clientX: 40, clientY: 40 });
      window.dispatchEvent(move);
      const up = new Event('pointerup', { bubbles: true });
      Object.assign(up, { pointerId: 7 });
      window.dispatchEvent(up);
      await waitFor(() => expect(names().indexOf('Verdant classic')).toBe(2), { timeout: 4000 });
    } finally {
      if (original) Object.defineProperty(document, 'elementFromPoint', original);
      else delete (document as unknown as { elementFromPoint?: unknown }).elementFromPoint;
    }
  });

  it('turns off New Year effects from Settings and hides the overlay', async () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    vi.setSystemTime(new Date(2026, 11, 31, 12, 0, 0));
    try {
      window.location.hash = '#/settings';
      render(() => <App />);
      const toggle = await screen.findByRole('switch', { name: 'Show New Year effects' }, { timeout: 4000 });
      await waitFor(() => expect(document.querySelector('.newyear-layer')).toBeTruthy());
      expect(toggle.getAttribute('aria-checked')).toBe('true');
      fireEvent.click(toggle);
      await waitFor(() => expect(document.querySelector('.newyear-layer')).toBeNull(), { timeout: 4000 });
      expect(toggle.getAttribute('aria-checked')).toBe('false');
    } finally {
      vi.useRealTimers();
    }
  });

  it('opens the command palette with Ctrl+K and can navigate to Skins', async () => {
    render(() => <App />);
    await screen.findByText('Cozy Fabric', {}, { timeout: 4000 });
    await new Promise((resolve) => setTimeout(resolve, 50));
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const palette = await screen.findByRole('dialog', { name: /Command palette/i });
    expect(palette).toBeTruthy();
    const skinsAction = screen.getByRole('option', { name: /Go to Skins/i });
    fireEvent.click(skinsAction);
    await waitFor(() => expect(window.location.hash).toBe('#/skins'));
  });

  it('filters installed content inside an instance', async () => {
    render(() => <App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Open Cozy Fabric' }, { timeout: 4000 }));
    await screen.findByRole('region', { name: 'Installed content' }, { timeout: 4000 });
    expect(await screen.findByText('Sodium', {}, { timeout: 4000 })).toBeTruthy();
    fireEvent.input(screen.getByLabelText('Search installed content'), { target: { value: 'lithium' } });
    await waitFor(() => expect(screen.queryByText('Sodium')).toBeNull());
    expect(screen.getByText('Lithium')).toBeTruthy();
    expect(screen.getByText('1 of 6')).toBeTruthy();
  });

  it('toggles Discord Rich Presence without exposing an application id field', async () => {
    window.location.hash = '#/settings';
    render(() => <App />);
    expect(await screen.findByRole('heading', { name: 'Discord Rich Presence' }, { timeout: 4000 })).toBeTruthy();
    const toggle = screen.getByRole('switch', { name: 'Show activity in Discord' });
    expect(toggle.getAttribute('aria-checked')).toBe('true');
    expect(screen.queryByLabelText('Discord application ID')).toBeNull();
    fireEvent.click(toggle);
    await waitFor(() => expect(toggle.getAttribute('aria-checked')).toBe('false'));
  });

  it('shows update status and checks GitHub from Settings', async () => {
    window.location.hash = '#/settings';
    render(() => <App />);
    expect(await screen.findByRole('heading', { name: 'Updates' }, { timeout: 4000 })).toBeTruthy();
    expect(await screen.findByText('Up to date', {}, { timeout: 4000 })).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText('Up to date', {}, { timeout: 4000 })).toBeTruthy();
  });

  it('shows local files in the instance content and hides remote-only actions', async () => {
    render(() => <App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Open Cozy Fabric' }, { timeout: 4000 }));
    expect(await screen.findByText('Custom Local Mod', {}, { timeout: 4000 })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Switch version of Custom Local Mod' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Update Custom Local Mod' })).toBeNull();
    expect(screen.getByRole('switch', { name: 'Disable Custom Local Mod' })).toBeTruthy();
  });

  it('lists CurseForge files in the instance version switcher', async () => {
    render(() => <App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Open Skyblock Studio' }, { timeout: 4000 }));
    fireEvent.click(await screen.findByRole('button', { name: 'Switch version of Just Enough Items' }, { timeout: 4000 }));
    expect(await screen.findByRole('dialog', { name: /Versions · Just Enough Items/i }, { timeout: 4000 })).toBeTruthy();
    expect(await screen.findByRole('button', { name: 'Switch' }, { timeout: 4000 })).toBeTruthy();
  });

  it('opens the instance folder from the actions menu', async () => {
    render(() => <App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Open Cozy Fabric' }, { timeout: 4000 }));
    fireEvent.click(await screen.findByRole('button', { name: 'Instance actions' }, { timeout: 4000 }));
    expect(await screen.findByRole('menuitem', { name: 'Open instance folder' })).toBeTruthy();
  });

  it('exports an instance to the picked destination', async () => {
    render(() => <App />);
    fireEvent.click(await screen.findByRole('button', { name: 'Open Cozy Fabric' }, { timeout: 4000 }));
    fireEvent.click(await screen.findByRole('button', { name: 'Instance actions' }, { timeout: 4000 }));
    fireEvent.click(await screen.findByRole('menuitem', { name: /Export instance/i }));
    expect(await screen.findByText('Instance exported', {}, { timeout: 4000 })).toBeTruthy();
  });
});
