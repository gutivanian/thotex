/** Minimal session storage: Bearer token + account email in localStorage. */

const TOKEN_KEY = 'thotex_token';
const EMAIL_KEY = 'thotex_email';

function safeGet(key: string): string | null {
	try {
		return localStorage.getItem(key);
	} catch {
		return null;
	}
}

function safeSet(key: string, value: string): void {
	try {
		localStorage.setItem(key, value);
	} catch {
		/* storage unavailable — session simply won't persist */
	}
}

function safeRemove(key: string): void {
	try {
		localStorage.removeItem(key);
	} catch {
		/* ignore */
	}
}

export function getToken(): string | null {
	return safeGet(TOKEN_KEY);
}

export function getEmail(): string | null {
	return safeGet(EMAIL_KEY);
}

export function setSession(token: string, email: string): void {
	safeSet(TOKEN_KEY, token);
	safeSet(EMAIL_KEY, email);
}

export function clearSession(): void {
	safeRemove(TOKEN_KEY);
	safeRemove(EMAIL_KEY);
}
