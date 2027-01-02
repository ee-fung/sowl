import { createSignal } from 'solid-js';

export type UpdateStatusHint = 'available' | 'up_to_date';

const [updateStatusHint, setUpdateStatusHint] = createSignal<UpdateStatusHint | null>(null);
export { updateStatusHint, setUpdateStatusHint };
