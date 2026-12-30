<script lang="ts">
	import { page } from '$app/state';
	import { mode } from 'mode-watcher';
	import * as v from 'valibot';

	import ActivityPreview from '#lib/components/ActivityPreview.svelte';
	import CopyButton from '#lib/components/CopyButton.svelte';
	import PaletteSwatches from '#lib/components/PaletteSwatches.svelte';
	import StatsCard, { type StatsState } from '#lib/components/StatsCard.svelte';
	import ValidationErrorList from '#lib/components/ValidationErrorList.svelte';
	import * as Empty from '#lib/components/ui/empty/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { API_ORIGIN, PUBLIC_STATS_ORIGIN, SITE_NAME } from '#lib/config.js';
	import { FIXED_PALETTE_VISUALS, isAdaptiveTheme, resolveFixedTheme } from '#lib/palettes.js';
	import {
		PublicStatsResponseSchema,
		parseViewParams,
		type ValidatedViewParams
	} from '#lib/schemas/heatmap-settings.js';
	import IconAlertCircle from '@tabler/icons-svelte/icons/alert-circle';
	import IconArrowLeft from '@tabler/icons-svelte/icons/arrow-left';
	import IconExternalLink from '@tabler/icons-svelte/icons/external-link';
	import IconMoon from '@tabler/icons-svelte/icons/moon';
	import IconSun from '@tabler/icons-svelte/icons/sun';

	type PageTheme = 'light' | 'dark';
	type ImageStatus = 'loading' | 'ready' | 'error';

	let parsedResult = $derived(parseViewParams(page.url.searchParams));
	let validParams = $derived(parsedResult.kind === 'valid' ? parsedResult.data : null);

	let pageTheme = $derived<PageTheme>(mode.current === 'dark' ? 'dark' : 'light');
	let previewThemeOverride = $state<PageTheme | null>(null);
	let previewTheme = $derived<PageTheme>(previewThemeOverride ?? pageTheme);

	let adaptive = $derived(validParams ? isAdaptiveTheme(validParams.theme) : false);
	let effectiveTheme = $derived(
		validParams ? resolveFixedTheme(validParams.theme, previewTheme) : 'dark'
	);
	let paletteVisual = $derived(FIXED_PALETTE_VISUALS[effectiveTheme]);

	function buildImageUrl(params: ValidatedViewParams, theme: string): string {
		const query = new URLSearchParams();
		query.set('id', params.id);
		query.set('theme', theme);
		if (params.timezone) query.set('timezone', params.timezone);
		if (params.year) query.set('year', params.year);
		if (params.ranges) query.set('ranges', params.ranges);
		if (params.cell_size !== undefined) query.set('cell_size', params.cell_size.toString());

		if (params.graphType === 'snake') {
			if (params.dot_size !== undefined) query.set('dot_size', params.dot_size.toString());
			if (params.speed !== undefined) query.set('speed', params.speed.toString());
			if (params.snake_color) query.set('snake_color', params.snake_color);
			return `${API_ORIGIN}/snake?${query.toString()}`;
		}

		if (params.format === 'png') query.set('format', 'png');
		if (params.padding !== undefined) query.set('padding', params.padding.toString());
		if (params.rounding !== undefined) query.set('rounding', params.rounding.toString());
		if (params.labels !== undefined) query.set('labels', String(params.labels));
		return `${API_ORIGIN}?${query.toString()}`;
	}

	function buildStatsUrl(params: ValidatedViewParams): string {
		const url = new URL(`${PUBLIC_STATS_ORIGIN}/${encodeURIComponent(params.id)}/stats`);
		url.searchParams.set('features', 'languages');
		if (params.year === 'current') {
			const year = new Date().getFullYear();
			url.searchParams.set('start_date', `${year}-01-01`);
			url.searchParams.set('end_date', `${year}-12-31`);
		} else if (params.year) {
			url.searchParams.set('start_date', `${params.year}-01-01`);
			url.searchParams.set('end_date', `${params.year}-12-31`);
		}
		return url.toString();
	}

	let imageUrl = $derived(validParams ? buildImageUrl(validParams, effectiveTheme) : '');
	let statsUrl = $derived(validParams ? buildStatsUrl(validParams) : null);
	let editUrl = $derived.by(() => {
		const params = new URLSearchParams(page.url.search);
		params.delete('standalone');
		return params.size ? `/?${params.toString()}` : '/';
	});
	let shareUrl = $derived(page.url.href);

	let imageState = $state<{
		url: string;
		status: ImageStatus;
		lastUrl: string;
		lastRevision: number;
	}>({
		url: '',
		status: 'loading',
		lastUrl: '',
		lastRevision: 0
	});
	let imageRevision = $state(0);

	$effect(() => {
		const nextUrl = imageUrl;
		if (!nextUrl) return;
		if (imageState.url === nextUrl && imageState.status === 'ready') return;
		imageState = {
			url: nextUrl,
			status: 'loading',
			lastUrl: imageState.lastUrl,
			lastRevision: imageState.lastRevision
		};
	});

	function retryImage() {
		if (!imageUrl) return;
		imageRevision += 1;
		imageState = {
			url: imageUrl,
			status: 'loading',
			lastUrl: imageState.lastUrl,
			lastRevision: imageState.lastRevision
		};
	}

	function handleImageLoad(url: string, revision: number) {
		if (imageState.status !== 'loading' || imageState.url !== url || imageRevision !== revision) {
			return;
		}
		imageState = { url, status: 'ready', lastUrl: url, lastRevision: revision };
	}

	function handleImageError(url: string, revision: number) {
		if (imageState.status !== 'loading' || imageState.url !== url || imageRevision !== revision) {
			return;
		}
		imageState = {
			url,
			status: 'error',
			lastUrl: imageState.lastUrl,
			lastRevision: imageState.lastRevision
		};
	}

	const STATS_TIMEOUT_MS = 12_000;
	let statsState = $state.raw<StatsState>({ status: 'idle' });
	let statsRetryCount = $state(0);

	$effect(() => {
		const url = statsUrl;
		void statsRetryCount;
		if (!url) {
			statsState = { status: 'idle' };
			return;
		}

		const controller = new AbortController();
		const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(STATS_TIMEOUT_MS)]);
		statsState = { status: 'loading' };

		fetch(url, { signal })
			.then(async (response) => {
				if (response.status === 404) {
					statsState = {
						status: 'error',
						message: 'No public Hackatime user was found for this ID.',
						retryable: false
					};
					return;
				}
				if (response.status === 403) {
					statsState = {
						status: 'error',
						message: 'This user has disabled public stats on Hackatime.',
						retryable: false
					};
					return;
				}
				if (!response.ok) {
					statsState = {
						status: 'error',
						message: `Hackatime returned HTTP ${response.status}.`,
						retryable: true
					};
					return;
				}

				const payload = await response.json();
				const parsed = v.safeParse(PublicStatsResponseSchema, payload);
				if (!parsed.success) {
					statsState = {
						status: 'error',
						message: 'Hackatime returned an unexpected stats format.',
						retryable: true
					};
					return;
				}

				statsState = {
					status: 'ready',
					data: {
						total_seconds: parsed.output.data.total_seconds,
						daily_average: parsed.output.data.daily_average,
						streak: parsed.output.data.streak,
						languages: parsed.output.data.languages
					}
				};
			})
			.catch((error: unknown) => {
				if (controller.signal.aborted) return;
				if (error instanceof DOMException && error.name === 'TimeoutError') {
					statsState = {
						status: 'error',
						message: 'Hackatime’s public stats API timed out.',
						retryable: true
					};
					return;
				}
				if (error instanceof DOMException && error.name === 'AbortError') return;
				statsState = {
					status: 'error',
					message: 'Could not reach Hackatime’s public stats API.',
					retryable: true
				};
			});

		return () => controller.abort();
	});

	let yearLabel = $derived(
		validParams?.year === 'current'
			? 'This calendar year'
			: validParams?.year
				? validParams.year
				: 'Last 365 days'
	);
	let pageTitle = $derived(
		validParams ? `${validParams.id} · ${SITE_NAME}` : `Activity Viewer · ${SITE_NAME}`
	);
</script>

<svelte:head>
	<title>{pageTitle}</title>
	<meta name="robots" content="noindex" />
</svelte:head>

<main class="mx-auto flex w-full max-w-5xl flex-col gap-6 px-4 py-6 sm:px-6 lg:py-8">
	{#if parsedResult.kind === 'missing-id'}
		<Empty.Root class="rounded-lg border border-dashed border-border bg-surface-subtle/50 py-16">
			<Empty.Header>
				<Empty.Media variant="icon">
					<IconAlertCircle />
				</Empty.Media>
				<Empty.Title>Missing Hackatime ID</Empty.Title>
				<Empty.Description>
					Pass an <code class="font-mono text-xs">?id=</code> query parameter or configure a graph in
					the builder.
				</Empty.Description>
			</Empty.Header>
			<Empty.Content>
				<Button href="/" size="sm">
					<IconArrowLeft data-icon="inline-start" />
					Open builder
				</Button>
			</Empty.Content>
		</Empty.Root>
	{:else if parsedResult.kind === 'invalid'}
		<Empty.Root class="rounded-lg border border-dashed border-border bg-surface-subtle/50 py-14">
			<Empty.Header>
				<Empty.Media variant="icon">
					<IconAlertCircle class="text-destructive" />
				</Empty.Media>
				<Empty.Title>Invalid viewer parameters</Empty.Title>
				<Empty.Description>Some query parameters could not be validated.</Empty.Description>
			</Empty.Header>
			<Empty.Content class="flex flex-col items-center gap-4">
				<ValidationErrorList errors={parsedResult.errors} />
				<Button href={editUrl} size="sm">
					<IconArrowLeft data-icon="inline-start" />
					Fix in builder
				</Button>
			</Empty.Content>
		</Empty.Root>
	{:else if validParams}
		<header
			class="flex flex-col gap-4 border-b border-border pb-5 sm:flex-row sm:items-end sm:justify-between"
		>
			<div class="min-w-0">
				<div class="flex flex-wrap items-center gap-2.5">
					<h1 class="truncate font-mono text-xl font-semibold tracking-tight sm:text-2xl">
						{validParams.id}
					</h1>
					<span
						class="inline-flex items-center gap-1.5 rounded-full border border-border bg-surface-subtle px-2.5 py-0.5 text-xs font-medium text-muted-foreground"
					>
						<PaletteSwatches colors={paletteVisual.colors} />
						{validParams.graphType === 'snake' ? 'Snake' : 'Heatmap'}
					</span>
				</div>
				<p class="mt-1 text-xs text-muted-foreground">
					{yearLabel} · {validParams.timezone} · {paletteVisual.label}
				</p>
			</div>

			<div class="flex flex-wrap items-center gap-2">
				{#if adaptive}
					<ToggleGroup.Root
						type="single"
						variant="outline"
						size="sm"
						value={previewTheme}
						onValueChange={(value) => {
							if (value === 'light' || value === 'dark') previewThemeOverride = value;
						}}
						aria-label="Preview backdrop theme"
					>
						<ToggleGroup.Item value="light" aria-label="Preview light mode" title="Light theme">
							<IconSun />
						</ToggleGroup.Item>
						<ToggleGroup.Item value="dark" aria-label="Preview dark mode" title="Dark theme">
							<IconMoon />
						</ToggleGroup.Item>
					</ToggleGroup.Root>
				{/if}
				<CopyButton text={shareUrl} label="Share link" copiedLabel="Copied" size="sm" />
				<Button
					href={imageUrl}
					target="_blank"
					rel="noopener noreferrer"
					variant="outline"
					size="sm"
				>
					<IconExternalLink data-icon="inline-start" />
					Raw {validParams.graphType === 'snake' ? 'SVG' : validParams.format.toUpperCase()}
				</Button>
			</div>
		</header>

		<ActivityPreview
			status={imageState.status}
			graphType={validParams.graphType}
			{paletteVisual}
			imageUrl={imageState.status === 'ready' ? imageState.url : imageState.lastUrl}
			imageRevision={imageState.lastRevision}
			pendingImageUrl={imageState.status === 'loading' ? imageUrl : ''}
			pendingRevision={imageRevision}
			onPendingLoad={handleImageLoad}
			onPendingError={handleImageError}
			alt={validParams.graphType === 'snake'
				? `Animated coding activity snake for ${validParams.id}`
				: `Coding activity heatmap for ${validParams.id}`}
			loadingText="Rendering graph…"
			errorTitle="Graph unavailable"
			errorDescription="Check that this Hackatime ID exists and has public stats enabled."
			onRetry={retryImage}
		/>

		<StatsCard
			state={statsState}
			{statsUrl}
			onRetry={() => {
				statsRetryCount += 1;
			}}
		/>
	{/if}
</main>
