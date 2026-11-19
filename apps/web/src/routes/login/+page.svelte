<script lang="ts">
	import markUrl from '$lib/assets/brand/mark.webp';
	import hero640 from '$lib/assets/brand/hero-640.webp';
	import hero1200 from '$lib/assets/brand/hero-1200.webp';
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { getToken, setSession } from '$lib/auth';
	import { ApiError, login, register } from '$lib/api';
	import { prefs, cycleTheme } from '$lib/prefs.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Art from '$lib/components/Art.svelte';

	let mode = $state<'login' | 'register'>('login');
	let email = $state('');
	let password = $state('');
	let displayName = $state('');
	let showPassword = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	/** Where to go after signing in (e.g. back to a share link). */
	function next(): string {
		try {
			const n = sessionStorage.getItem('thotex_after_login');
			sessionStorage.removeItem('thotex_after_login');
			if (n && n.startsWith('/')) return n;
		} catch {
			/* ignore */
		}
		return '/projects';
	}

	onMount(() => {
		if (getToken()) goto(next(), { replaceState: true });
		// Links such as the landing page's "Start writing" open the sign-up form.
		if (new URLSearchParams(location.search).get('mode') === 'register') mode = 'register';
	});

	async function submit() {
		error = null;
		const em = email.trim();
		if (!em || !password) {
			error = 'Email and password are required.';
			return;
		}
		busy = true;
		try {
			const res =
				mode === 'login'
					? await login(em, password)
					: await register(em, password, displayName.trim() || em.split('@')[0] || em);
			let token = res.token;
			if (!token) {
				// Some backends return only {user_id} on register — fall back to login.
				try {
					token = (await login(em, password)).token;
				} catch {
					token = undefined;
				}
			}
			if (!token) {
				error = 'Account created, but the server did not return a session token. Please sign in.';
				mode = 'login';
				return;
			}
			setSession(token, em);
			goto(next());
		} catch (e) {
			error =
				e instanceof ApiError
					? `${e.message}${e.code ? ` (${e.code})` : ''}`
					: e instanceof Error
						? e.message
						: String(e);
		} finally {
			busy = false;
		}
	}

	function setMode(m: typeof mode) {
		mode = m;
		error = null;
	}
</script>

<svelte:head>
	<title>{mode === 'login' ? 'Sign in' : 'Create account'} — ThoTeX</title>
</svelte:head>

<div class="page">
	<header class="nav">
		<span class="brand"><img class="mark" src={markUrl} alt="" aria-hidden="true" />ThoTeX</span>
		<button class="icon-btn" onclick={cycleTheme} aria-label={`Theme: ${prefs.theme}`} title={`Theme: ${prefs.theme}`}>
			<Icon name={prefs.theme === 'dark' ? 'moon' : prefs.theme === 'light' ? 'sun' : 'monitor'} />
		</button>
	</header>

	<main>
		<section class="hero">
			<p class="eyebrow">Collaborative LaTeX, self-hosted</p>
			<h1>Write papers people <span class="ink">come back</span> to.</h1>
			<p class="lede">
				Source on the left, typeset PDF on the right. XeLaTeX compiles, live co-editing, and every file stays plain LaTeX you can take anywhere.
			</p>
			<ul class="points">
				<li><Art name="feature-compile" size={44} /> One-key recompile with structured error logs</li>
				<li><Art name="feature-collab" size={44} /> Real-time collaboration on any file</li>
				<li><Art name="feature-outline" size={44} /> Outline, project search and word count</li>
			</ul>
			<img class="hero-art" src={hero1200} srcset={`${hero640} 640w, ${hero1200} 1200w`} sizes="(max-width: 900px) 0px, 640px" width="1200" height="800" alt="" aria-hidden="true" decoding="async" />
		</section>

		<section class="card" aria-labelledby="form-title">
			<h2 id="form-title">{mode === 'login' ? 'Welcome back' : 'Create your account'}</h2>
			<div class="seg" role="tablist" aria-label="Account">
				<button role="tab" aria-selected={mode === 'login'} class:active={mode === 'login'} onclick={() => setMode('login')}>Sign in</button>
				<button role="tab" aria-selected={mode === 'register'} class:active={mode === 'register'} onclick={() => setMode('register')}>Register</button>
			</div>
			<form
				onsubmit={(e) => {
					e.preventDefault();
					void submit();
				}}
			>
				{#if mode === 'register'}
					<label>
						<span>Display name</span>
						<input class="field" type="text" bind:value={displayName} autocomplete="name" placeholder="Ada Lovelace" />
					</label>
				{/if}
				<label>
					<span>Email</span>
					<input class="field" type="email" bind:value={email} autocomplete="email" required placeholder="you@example.com" />
				</label>
				<label>
					<span>Password</span>
					<span class="pw">
						<input
							class="field"
							type={showPassword ? 'text' : 'password'}
							bind:value={password}
							autocomplete={mode === 'login' ? 'current-password' : 'new-password'}
							required
						/>
						<button type="button" class="pw-toggle" onclick={() => (showPassword = !showPassword)} aria-pressed={showPassword}>
							{showPassword ? 'Hide' : 'Show'}
						</button>
					</span>
				</label>
				{#if error}
					<p class="error" role="alert"><Icon name="alert-circle" size={15} /> {error}</p>
				{/if}
				<button type="submit" disabled={busy} class="btn primary lg submit">
					{busy ? 'Please wait…' : mode === 'login' ? 'Sign in' : 'Create account'}
				</button>
			</form>
			<p class="switch">
				{#if mode === 'login'}
					New to ThoTeX? <button class="link" onclick={() => setMode('register')}>Create an account</button>
				{:else}
					Already have an account? <button class="link" onclick={() => setMode('login')}>Sign in</button>
				{/if}
			</p>
		</section>
	</main>
</div>

<style>
	.page {
		min-height: 100vh;
		min-height: 100dvh;
		display: flex;
		flex-direction: column;
		background: var(--c-bg);
	}
	.nav {
		display: flex;
		align-items: center;
		justify-content: space-between;
		max-width: 1160px;
		width: 100%;
		margin: 0 auto;
		padding: var(--space-6) var(--space-6) 0;
	}
	.brand {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 22px;
		letter-spacing: -0.02em;
	}
	.mark {
		display: block;
		width: 30px;
		height: 30px;
		border-radius: 8px;
	}
	main {
		flex: 1;
		display: grid;
		grid-template-columns: minmax(0, 1.25fr) minmax(320px, 400px);
		align-items: center;
		gap: var(--space-12);
		max-width: 1160px;
		width: 100%;
		margin: 0 auto;
		padding: var(--space-8) var(--space-6) var(--space-12);
	}
	.eyebrow {
		margin: 0 0 var(--space-4);
		font-size: 12px;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--c-primary-text);
	}
	h1 {
		margin: 0;
		font-size: clamp(2.6rem, 6vw, 4.6rem);
		font-weight: 600;
		line-height: 1.02;
		letter-spacing: -0.04em;
	}
	.lede {
		max-width: 46ch;
		margin: var(--space-6) 0 0;
		font-size: 16px;
		line-height: 1.6;
		color: var(--c-muted);
	}
	.points {
		list-style: none;
		margin: var(--space-6) 0 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.points li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		font-size: 14px;
	}
	.hero-art {
		display: block;
		width: 100%;
		max-width: 560px;
		height: auto;
		margin-top: var(--space-6);
	}
	.card {
		padding: var(--space-6);
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-xl);
		box-shadow: var(--shadow-md);
	}
	h2 {
		margin: 0 0 var(--space-4);
		font-size: 1.6rem;
	}
	.seg {
		display: flex;
		padding: 3px;
		gap: 2px;
		margin-bottom: var(--space-5);
		border-radius: var(--radius-md);
		background: var(--c-surface);
		border: 1px solid var(--c-border);
	}
	.seg button {
		flex: 1;
		height: 32px;
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--c-muted);
		font-weight: 500;
	}
	.seg button.active {
		background: var(--c-panel);
		color: var(--c-fg);
		box-shadow: var(--shadow-sm);
	}
	form {
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
	}
	label {
		display: flex;
		flex-direction: column;
		gap: 6px;
		font-size: 13px;
		font-weight: 500;
	}
	label .field {
		height: 40px;
	}
	.pw {
		position: relative;
		display: block;
	}
	.pw .field {
		padding-right: 64px;
	}
	.pw-toggle {
		position: absolute;
		right: 6px;
		top: 50%;
		transform: translateY(-50%);
		height: 28px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--c-primary-text);
		font-size: 12px;
		font-weight: 600;
	}
	.pw-toggle:not(:disabled):active {
		transform: translateY(-50%) scale(0.97);
	}
	.error {
		display: flex;
		align-items: flex-start;
		gap: var(--space-2);
		margin: 0;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-md);
		background: var(--c-error-soft);
		color: var(--c-error);
		font-size: 13px;
	}
	.submit {
		width: 100%;
		margin-top: var(--space-1);
	}
	.switch {
		margin: var(--space-5) 0 0;
		text-align: center;
		font-size: 13px;
		color: var(--c-muted);
	}
	.link {
		padding: 0;
		border: none;
		background: none;
		color: var(--c-primary-text);
		font-weight: 600;
		text-decoration: underline;
		text-decoration-color: var(--c-accent);
		text-underline-offset: 3px;
	}
	@media (max-width: 860px) {
		main {
			grid-template-columns: 1fr;
			gap: var(--space-8);
			padding-top: var(--space-6);
		}
		.points,
		.hero-art {
			display: none;
		}
		.nav {
			padding: var(--space-4) var(--space-4) 0;
		}
		main {
			padding-left: var(--space-4);
			padding-right: var(--space-4);
		}
	}
</style>
