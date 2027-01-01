import { createSignal } from 'solid-js';

export type UpdateStatusHint = 'available' | 'up_to_date';

// SettingsView is unmounted on route changes, so the latest check result lives
// here for the lifetime of this WebUI session and resets when it is reopened.
const [updateStatusHint, setUpdateStatusHint] = createSignal<UpdateStatusHint | null>(null);
export { updateStatusHint, setUpdateStatusHint };
