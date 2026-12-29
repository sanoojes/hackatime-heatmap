<script lang="ts">
	import type { Snippet } from 'svelte';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { cn } from '#lib/utils.js';
	import type { GraphType } from '#lib/schemas/heatmap-settings.js';
	import IconAlertCircle from '@tabler/icons-svelte/icons/alert-circle';
	import IconPhotoOff from '@tabler/icons-svelte/icons/photo-off';
	import IconRefresh from '@tabler/icons-svelte/icons/refresh';

	type PreviewStatus = 'idle' | 'invalid' | 'debouncing' | 'loading' | 'ready' | 'error';
	type ThemeKey = 'light' | 'dark' | 'default';

	interface Props {
		status: PreviewStatus;
		graphType?: GraphType;
		imageUrl?: string;
		svgMarkup?: string;
		alt: string;
		theme?: 'light' | 'dark';
		href?: string;
		linkTitle?: string;
		minHeightClass?: string;
		loadingText?: string;
		errorTitle?: string;
		errorDescription?: string;
		onRetry?: () => void;
		children?: Snippet;
	}

	const SURFACE_CLASSES: Record<ThemeKey, string> = {
		light: 'border-zinc-200 bg-white',
		dark: 'border-zinc-800 bg-zinc-950',
		default: 'bg-background'
	};

	const SKELETON_CLASSES: Record<ThemeKey, string> = {
		light: 'bg-zinc-200',
		dark: 'bg-zinc-800',
		default: ''
	};

	let {
		status,
		graphType = 'heatmap',
		imageUrl = '',
		svgMarkup = '',
		alt,
		theme,
		href,
		linkTitle,
		minHeightClass = 'min-h-48 sm:min-h-64',
		loadingText = 'Loading preview…',
		errorTitle = 'Preview unavailable',
		errorDescription = 'The activity image could not be loaded right now.',
		onRetry,
		children
	}: Props = $props();

	let themeKey = $derived<ThemeKey>(theme ?? 'default');
	let frameClass = $derived(
		cn(
			'flex w-full items-center justify-center overflow-x-auto rounded-md border p-4 transition-colors',
			SURFACE_CLASSES[themeKey],
			minHeightClass
		)
	);
	let aspectClass = $derived(graphType === 'snake' ? 'aspect-[55/12]' : 'aspect-[53/7]');

	function mountSvg(markup: string) {
		return (node: HTMLDivElement) => {
			if (!markup) return;
			const parsed = new DOMParser().parseFromString(markup, 'image/svg+xml');
			const svg = parsed.documentElement;
			if (svg.localName !== 'svg' || parsed.querySelector('parsererror')) return;
			node.replaceChildren(svg);
			return () => node.replaceChildren();
		};
	}
</script>

{#if status === 'invalid'}
	<Empty.Root class={cn('border', minHeightClass)}>
		<Empty.Header>
			<Empty.Media variant="icon">
				<IconAlertCircle class="text-destructive" />
			</Empty.Media>
			<Empty.Title>{errorTitle}</Empty.Title>
			<Empty.Description>{errorDescription}</Empty.Description>
		</Empty.Header>
		{#if children}
			<Empty.Content>
				{@render children()}
			</Empty.Content>
		{/if}
	</Empty.Root>
{:else if status === 'debouncing' || status === 'loading' || status === 'idle'}
	<div class={frameClass} role="status" aria-live="polite" aria-label={loadingText}>
		<Skeleton
			class={cn('w-full max-w-full rounded-sm', aspectClass, SKELETON_CLASSES[themeKey])}
			aria-hidden="true"
		/>
		<span class="sr-only">{loadingText}</span>
	</div>
{:else if status === 'error'}
	<Empty.Root class={cn('border', minHeightClass)}>
		<Empty.Header>
			<Empty.Media variant="icon">
				<IconPhotoOff />
			</Empty.Media>
			<Empty.Title>{errorTitle}</Empty.Title>
			<Empty.Description>{errorDescription}</Empty.Description>
		</Empty.Header>
		{#if onRetry}
			<Empty.Content>
				<Button variant="outline" size="sm" onclick={onRetry}>
					<IconRefresh data-icon="inline-start" />
					Try again
				</Button>
			</Empty.Content>
		{/if}
	</Empty.Root>
{:else if svgMarkup}
	<div
		class={cn(frameClass, '[&>svg]:h-auto [&>svg]:max-h-120 [&>svg]:max-w-full')}
		{@attach mountSvg(svgMarkup)}
	></div>
{:else if imageUrl}
	{#if href}
		<a {href} title={linkTitle} class={frameClass}>
			<img
				src={imageUrl}
				{alt}
				decoding="sync"
				fetchpriority="high"
				class="max-h-120 max-w-full object-contain"
			/>
		</a>
	{:else}
		<div class={frameClass}>
			<img
				src={imageUrl}
				{alt}
				decoding="sync"
				fetchpriority="high"
				class="max-h-120 max-w-full object-contain"
			/>
		</div>
	{/if}
{/if}