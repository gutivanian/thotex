/** Lightweight toast queue for transient success/error notices. */

export type ToastKind = 'info' | 'success' | 'error';

export interface Toast {
	id: number;
	kind: ToastKind;
	message: string;
	action?: ToastAction;
}

export interface ToastAction {
	label: string;
	run: () => void;
}

let nextId = 1;
export const toasts = $state<Toast[]>([]);

export function dismissToast(id: number): void {
	const i = toasts.findIndex((t) => t.id === id);
	if (i >= 0) toasts.splice(i, 1);
}

export function toast(message: string, kind: ToastKind = 'info', ms = kind === 'error' ? 7000 : 3500, action?: ToastAction): void {
	const id = nextId++;
	toasts.push({ id, kind, message, action });
	setTimeout(() => dismissToast(id), ms);
}
