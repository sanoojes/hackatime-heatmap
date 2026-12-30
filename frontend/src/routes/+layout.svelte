<script lang="ts">
	import { page } from '$app/state';
	import '../app.css';
	import favicon from '#lib/assets/favicon.svg';
	import { ModeWatcher, mode, toggleMode } from 'mode-watcher';
	import { Button } from '#lib/components/ui/button/index.js';
	import {
		API_ORIGIN,
		AUTHOR_NAME,
		AUTHOR_URL,
		HACKATIME_URL,
		ORIGINAL_AUTHOR,
		ORIGINAL_REPO_URL,
		SITE_NAME
	} from '#lib/config.js';
	import IconArrowLeft from '@tabler/icons-svelte/icons/arrow-left';
	import IconBook from '@tabler/icons-svelte/icons/book';
	import IconBrandGithub from '@tabler/icons-svelte/icons/brand-github';
	import IconMoon from '@tabler/icons-svelte/icons/moon';
	import IconSun from '@tabler/icons-svelte/icons/sun';

	let { children } = $props();

	let isDark = $derived(mode.current === 'dark');
	let isViewPage = $derived(page.url.pathname.startsWith('/view'));
	let editUrl = $derived.by(() => {
		if (!isViewPage) return '/';
		const params = new URLSearchParams(page.url.search);
		params.delete('standalone');
		return params.size ? `/?${params.toString()}` : '/';
	});
</script>

<svelte:head>
	<link rel="icon" href={favicon} type="image/svg+xml" />
	<link rel="author" href={AUTHOR_URL} />
	<meta name="author" content={AUTHOR_NAME} />
	<meta name="theme-color" content="#fbfcfb" media="(prefers-color-scheme: light)" />
	<meta name="theme-color" content="#0d1110" media="(prefers-color-scheme: dark)" />
	<meta property="og:site_name" content={SITE_NAME} />
</svelte:head>

<ModeWatcher />

<div class="flex min-h-screen flex-col bg-background text-foreground">
	<a
		href="#main-content"
		class="sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-50 focus:rounded-md focus:border focus:bg-background focus:px-3 focus:py-2 focus:text-sm focus:font-medium focus:shadow-sm"
	>
		Skip to main content
	</a>

	<header class="sticky top-0 z-30 border-b border-border bg-background/85 backdrop-blur-md">
		<div class="mx-auto flex h-14 w-full max-w-7xl items-center justify-between gap-4 px-4 sm:px-6">
			<a
				href="/"
				class="inline-flex items-center gap-2.5 text-sm font-semibold tracking-tight transition-opacity hover:opacity-80"
				aria-label={`${SITE_NAME} home`}
			>
				<span
					class="grid size-6 shrink-0 grid-cols-2 gap-0.5 rounded-[5px] border border-border bg-surface-subtle p-1"
					aria-hidden="true"
				>
					<span class="rounded-[1px] bg-[var(--chart-2)]"></span>
					<span class="rounded-[1px] bg-[var(--chart-5)]"></span>
					<span class="rounded-[1px] bg-[var(--chart-1)]"></span>
					<span class="rounded-[1px] bg-[var(--chart-4)]"></span>
				</span>
				<span class="whitespace-nowrap">{SITE_NAME}</span>
			</a>

			<nav class="flex items-center gap-1 sm:gap-1.5" aria-label="Main navigation">
				{#if isViewPage}
					<Button variant="outline" size="sm" href={editUrl}>
						<IconArrowLeft data-icon="inline-start" />
						Edit in builder
					</Button>
				{:else}
					<Button
						variant="ghost"
						size="sm"
						href={`${API_ORIGIN}/docs`}
						class="text-muted-foreground hover:text-foreground"
					>
						<IconBook data-icon="inline-start" />
						<span class="hidden sm:inline">API docs</span>
					</Button>
					<Button
						variant="ghost"
						size="sm"
						href={ORIGINAL_REPO_URL}
						target="_blank"
						rel="noopener noreferrer"
						class="hidden text-muted-foreground hover:text-foreground sm:inline-flex"
					>
						<IconBrandGithub data-icon="inline-start" />
						GitHub
					</Button>
				{/if}
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={toggleMode}
					aria-label={isDark ? 'Switch to light mode' : 'Switch to dark mode'}
					class="text-muted-foreground hover:text-foreground"
				>
					{#if isDark}
						<IconSun />
					{:else}
						<IconMoon />
					{/if}
				</Button>
			</nav>
		</div>
	</header>

	<div id="main-content" class="flex-1">
		{@render children?.()}
	</div>

	<footer class="border-t border-border">
		<div
			class="mx-auto flex w-full max-w-7xl flex-col gap-2 px-4 py-4 text-xs text-muted-foreground sm:flex-row sm:items-center sm:justify-between sm:px-6"
		>
			<p>
				Built by
				<a
					href={AUTHOR_URL}
					target="_blank"
					rel="noopener noreferrer"
					class="text-foreground underline-offset-4 hover:underline"
				>
					{AUTHOR_NAME}
				</a>
				· Based on
				<a
					href={ORIGINAL_REPO_URL}
					target="_blank"
					rel="noopener noreferrer"
					class="underline-offset-4 hover:text-foreground hover:underline"
				>
					hackatime-heatmap
				</a>
				by {ORIGINAL_AUTHOR}.
			</p>
			<div class="flex items-center gap-4">
				<a
					href={HACKATIME_URL}
					target="_blank"
					rel="noopener noreferrer"
					class="hover:text-foreground"
				>
					Hackatime
				</a>
				<a href={`${API_ORIGIN}/docs`} class="hover:text-foreground">API docs</a>
				<a
					href={AUTHOR_URL}
					target="_blank"
					rel="noopener noreferrer"
					class="hover:text-foreground"
				>
					sanooj.uk
				</a>
			</div>
		</div>
	</footer>
</div>
