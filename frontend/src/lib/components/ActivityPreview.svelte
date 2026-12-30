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
		imageRevision?: number;
		pendingImageUrl?: string;
		pendingRevision?: number;
		alt: string;
		paletteVisual?: PaletteVisual;
		theme?: 'light' | 'dark';
		href?: string;
		linkTitle?: string;
		minHeightClass?: string;
		loadingText?: string;
		errorTitle?: string;
		errorDescription?: string;
		onPendingLoad?: (url: string, revision: number) => void;
		onPendingError?: (url: string, revision: number) => void;
		onRetry?: () => void;
		children?: Snippet;
	}

	let {
		status,
		graphType = 'heatmap',
		imageUrl = '',
		imageRevision = 0,
		pendingImageUrl = '',
		pendingRevision = 0,
		alt,
		paletteVisual,
		theme,
		href,
		linkTitle,
		minHeightClass = 'min-h-48 sm:min-h-56',
		loadingText = 'Updating preview…',
		errorTitle = 'Preview unavailable',
		errorDescription = 'The activity image could not be loaded right now.',
		onPendingLoad,
		onPendingError,
		onRetry,
		children
	}: Props = $props();

	let resolvedVisual = $derived(
		paletteVisual ?? FIXED_PALETTE_VISUALS[theme === 'dark' ? 'dark' : 'light']
	);
	let aspectClass = $derived(graphType === 'snake' ? 'aspect-[55/12]' : 'aspect-[53/7]');
	let isBusy = $derived(status === 'debouncing' || status === 'loading' || status === 'idle');
	let hasCachedImage = $derived(Boolean(imageUrl));
	let pendingKey = $derived(pendingImageUrl ? `${pendingImageUrl}\0${pendingRevision}` : '');
	let readyKey = $derived(imageUrl ? `${imageUrl}\0${imageRevision}` : '');

	type RenderLayer = {
		key: string;
		url: string;
		revision: number;
		kind: 'ready' | 'dimmed' | 'pending';
	};

	let layers = $derived.by<RenderLayer[]>(() => {
		const list: RenderLayer[] = [];
		if (imageUrl && (!isBusy || readyKey !== pendingKey)) {
			list.push({
				key: readyKey,
				url: imageUrl,
				revision: imageRevision,
				kind: isBusy ? 'dimmed' : 'ready'
			});
		}
		if (isBusy && pendingImageUrl) {
			list.push({
				key: pendingKey,
				url: pendingImageUrl,
				revision: pendingRevision,
				kind: 'pending'
			});
		}
		return list;
	});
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
		{#if isBusy && !hasCachedImage}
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
		{/if}

		{#each layers as layer (layer.key)}
			{#if layer.kind === 'ready' && href}
				<a
					{href}
					title={linkTitle}
					class="flex w-full items-center justify-center rounded-sm transition-opacity outline-none hover:opacity-90 focus-visible:ring-2 focus-visible:ring-ring"
				>
					<img
						src={layer.url}
						{alt}
						decoding="async"
						fetchpriority="high"
						class="max-h-120 max-w-full object-contain"
					/>
				</a>
			{:else}
				<img
					src={layer.url}
					alt={layer.kind === 'pending' ? '' : alt}
					aria-hidden={layer.kind === 'pending' ? true : undefined}
					decoding="async"
					fetchpriority={layer.kind === 'dimmed' ? undefined : 'high'}
					class={layer.kind === 'pending'
						? 'pointer-events-none absolute max-h-120 max-w-full object-contain opacity-0'
						: layer.kind === 'dimmed'
							? 'max-h-120 max-w-full object-contain opacity-45 transition-opacity duration-150'
							: 'max-h-120 max-w-full object-contain'}
					onload={layer.kind === 'pending'
						? () => onPendingLoad?.(layer.url, layer.revision)
						: undefined}
					onerror={layer.kind === 'pending'
						? () => onPendingError?.(layer.url, layer.revision)
						: undefined}
				/>
			{/if}
		{/each}

		{#if isBusy && hasCachedImage}
			<div
				role="status"
				aria-live="polite"
				class="pointer-events-none absolute top-3 right-3 inline-flex items-center gap-1.5 rounded-full border border-border bg-background/90 px-2.5 py-1 text-xs font-medium text-foreground shadow-xs backdrop-blur-sm dark:shadow-none"
			>
				<IconLoader2 class="size-3.5 animate-spin text-primary" aria-hidden="true" />
				<span>{loadingText}</span>
			</div>
		{/if}
	</div>
{/if}
