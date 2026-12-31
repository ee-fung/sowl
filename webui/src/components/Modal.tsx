import { onCleanup, onMount, type JSX } from 'solid-js';

interface ModalProps {
  title: string;
  children: JSX.Element;
  actions?: JSX.Element;
  dismissible?: boolean;
  onClose?: () => void;
}

let modalSeq = 0;

export function Modal(props: ModalProps) {
  const titleId = `sowl-modal-title-${++modalSeq}`;
  let dialogRef: HTMLDivElement | undefined;
  const canDismiss = () => props.dismissible !== false && Boolean(props.onClose);

  onMount(() => {
    const prevActive = document.activeElement as HTMLElement | null;
    dialogRef?.focus();
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';

    const onKeyDown = (ev: KeyboardEvent) => {
      if (ev.key === 'Escape' && canDismiss() && props.onClose) {
        ev.stopPropagation();
        props.onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    onCleanup(() => {
      window.removeEventListener('keydown', onKeyDown);
      document.body.style.overflow = prevOverflow;
      prevActive?.focus?.();
    });
  });

  return (
    <div
      class="modal-backdrop"
      onClick={(ev) => {
        if (ev.target === ev.currentTarget && canDismiss() && props.onClose) props.onClose();
      }}
    >
      <div
        ref={dialogRef}
        class="modal-card"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabindex={-1}
      >
        <h2 class="modal-title" id={titleId}>{props.title}</h2>
        <div class="modal-body">{props.children}</div>
        {props.actions ? <div class="modal-actions">{props.actions}</div> : null}
      </div>
    </div>
  );
}
