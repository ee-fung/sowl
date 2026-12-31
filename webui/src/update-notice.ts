import { createSignal } from 'solid-js';

// SettingsView is unmounted on every route change, so the newest version a check
// reported lives here to keep the red-dot hint alive across navigation.
const [availableUpdate, setAvailableUpdate] = createSignal<string | null>(null);
export { availableUpdate, setAvailableUpdate };
