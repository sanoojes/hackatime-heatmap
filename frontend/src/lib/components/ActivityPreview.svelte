<script lang="ts">
	import type { Snippet } from 'svelte';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import { FIXED_PALETTE_VISUALS, type PaletteVisual } from '#lib/palettes.js';
	import { cn } from '#lib/utils.js';
	import type { GraphType } from '#lib/schemas/heatmap-settings.js';
	import IconAlertCircle from '@tabler/icons-svelte/icons/alert-circle';
	import IconLoader2 from '@tabler/icons-svelte/icons/loader-2';
	import IconPhotoOff from '@tabler/icons-svelte/icons/photo-off';
	import IconRefresh from '@tabler/icons-svelte/icons/refresh';

	type PreviewStatus = 'idle' | 'invalid' | 'debouncing' | 'loading' | 'ready' | 'error';

	interface Props {
		status: PreviewStatus;
		graphType?: GraphType;
		imageUrl?: string;
		alt: string;
		paletteVisual?: PaletteVisual;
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

	let {
		status,
		graphType = 'heatmap',
		imageUrl = '',
		alt,
		paletteVisual,
		theme,
		href,
		linkTitle,
		minHeightClass = 'min-h-48 sm:min-h-56',
		loadingText = 'Updating preview…',
		errorTitle = 'Preview unavailable',
		errorDescription = 'The activity image could not be loaded right now.',
		onRetry,
		children
	}: Props = $props();

	let resolvedVisual = $derived(
		paletteVisual ?? FIXED_PALETTE_VISUALS[theme === 'dark' ? 'dark' : 'light']
	);
	let aspectClass = $derived(graphType === 'snake' ? 'aspect-[55/12]' : 'aspect-[53/7]');
	let isBusy = $derived(status === 'debouncing' || status === 'loading' || status === 'idle');
	let hasCachedImage = $derived(Boolean(imageUrl));
</script>

{#if status === 'invalid'}
	<Empty.Root
		class={cn('rounded-lg border border-dashed border-border bg-surface-subtle/50', minHeightClass)}
	>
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
{:else if status === 'error'}
	<Empty.Root
		class={cn('rounded-lg border border-dashed border-border bg-surface-subtle/50', minHeightClass)}
	>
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
{:else}
	<div
		class={cn(
			'relative flex w-full items-center justify-center overflow-x-auto rounded-lg border p-5 transition-colors duration-200 sm:p-7',
			minHeightClass
		)}
		style:background-color={resolvedVisual.backdrop}
		style:border-color={resolvedVisual.border}
		aria-busy={isBusy}
	>
		{#if isBusy && hasCachedImage}
			<img
				src={imageUrl}
				{alt}
				decoding="sync"
				class="max-h-120 max-w-full object-contain opacity-45 transition-opacity duration-150"
			/>
			<div
				role="status"
				aria-live="polite"
				class="pointer-events-none absolute top-3 right-3 inline-flex items-center gap-1.5 rounded-full border border-border bg-background/90 px-2.5 py-1 text-xs font-medium text-foreground shadow-xs backdrop-blur-sm dark:shadow-none"
			>
				<IconLoader2 class="size-3.5 animate-spin text-primary" aria-hidden="true" />
				<span>{loadingText}</span>
			</div>
		{:else if isBusy}
			<div
				class="flex w-full flex-col items-center justify-center gap-3"
				role="status"
				aria-live="polite"
				aria-label={loadingText}
			>
				<Skeleton
					class={cn('w-full max-w-full rounded-sm', aspectClass)}
					style={`background-color: ${resolvedVisual.skeleton}`}
					aria-hidden="true"
				/>
				<span class="sr-only">{loadingText}</span>
			</div>
		{:else if imageUrl}
			{#if href}
				<a
					{href}
					title={linkTitle}
					class="flex w-full items-center justify-center rounded-sm transition-opacity outline-none hover:opacity-90 focus-visible:ring-2 focus-visible:ring-ring"
				>
					<img
						src={imageUrl}
						{alt}
						decoding="sync"
						fetchpriority="high"
						class="max-h-120 max-w-full object-contain"
					/>
				</a>
			{:else}
				<img
					src={imageUrl}
					{alt}
					decoding="sync"
					fetchpriority="high"
					class="max-h-120 max-w-full object-contain"
				/>
			{/if}
		{/if}
	</div>
{/if}
