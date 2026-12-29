<script lang="ts">
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { mode } from 'mode-watcher';
	import {
		createForm,
		Field as FormField,
		Form,
		getInput,
		isValid,
		reset,
		setInput,
		type FieldElementProps,
		type SubmitHandler
	} from '@formisch/svelte';
	import type { HTMLInputTypeAttribute } from 'svelte/elements';
	import * as v from 'valibot';

	import ActivityPreview from '#lib/components/ActivityPreview.svelte';
	import CodeSnippet from '#lib/components/CodeSnippet.svelte';
	import CopyButton from '#lib/components/CopyButton.svelte';
	import ValidationErrorList from '#lib/components/ValidationErrorList.svelte';
	import * as Card from '#lib/components/ui/card/index.js';
	import * as Field from '#lib/components/ui/field/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import { Separator } from '#lib/components/ui/separator/index.js';
	import IconMoon from '@tabler/icons-svelte/icons/moon';
	import IconRefresh from '@tabler/icons-svelte/icons/refresh';
	import IconSun from '@tabler/icons-svelte/icons/sun';
	import { API_ORIGIN, AUTHOR_NAME, AUTHOR_URL, ORIGINAL_REPO_URL, SITE_NAME } from '#lib/config.js';
	import {
		BUILDER_FIELD_META,
		FIXED_THEMES,
		HeatmapSettingsSchema,
		RangesObjectSchema,
		SNAKE_DEFAULT_CELL_SIZE,
		extractValidationErrors,
		type FixedTheme,
		type GraphType,
		type HeatmapSettingsInput,
		type HeatmapSettingsOutput,
		type OutputFormat,
		type Palette,
		type ThemeMode,
		type YearMode
	} from '#lib/schemas/heatmap-settings.js';

	type PageTheme = 'light' | 'dark';
	type PreviewStatus = 'invalid' | 'debouncing' | 'loading' | 'ready' | 'error';
	type PreviewSlot =
		| { status: 'idle'; url: '' }
		| { status: 'loading'; url: string; revision: number }
		| { status: 'ready'; url: string }
		| { status: 'error'; url: string };
	type SelectOption = { value: string; label: string };
	type InputOptions = {
		type?: HTMLInputTypeAttribute;
		min?: number;
		max?: number;
		step?: number;
		placeholder?: string;
		readonly?: boolean;
		autocomplete?: 'off';
		spellcheck?: boolean;
		class?: string;
	};
	type ResettableField =
		| 'customYear'
		| 'timezone'
		| 'padding'
		| 'rounding'
		| 'dotSize'
		| 'speed'
		| 'snakeColor';

	const YEAR_OPTIONS: SelectOption[] = [
		{ value: 'recent', label: 'Last 365 days' },
		{ value: 'current', label: 'This calendar year' },
		{ value: 'custom', label: 'Choose a year' }
	];
	const THEME_OPTIONS: SelectOption[] = [
		{ value: 'adaptive', label: 'Follow viewer theme' },
		{ value: 'fixed', label: 'Use one theme' }
	];
	const OUTPUT_FORMAT_OPTIONS: SelectOption[] = [
		{ value: 'svg', label: 'SVG' },
		{ value: 'png', label: 'PNG' }
	];
	const ADAPTIVE_PALETTE_OPTIONS: SelectOption[] = [
		{ value: 'github', label: 'GitHub' },
		{ value: 'catppuccin', label: 'Catppuccin' }
	];
	const FIXED_PALETTE_OPTIONS: SelectOption[] = [
		{ value: 'dark', label: 'GitHub dark' },
		{ value: 'light', label: 'GitHub light' },
		{ value: 'catppuccin_dark', label: 'Catppuccin Mocha' },
		{ value: 'catppuccin_light', label: 'Catppuccin Latte' }
	];

	const SEO_TITLE = `${SITE_NAME} Builder · Activity Graphs & Snake Animations`;
	const SEO_DESCRIPTION =
		'Customize and embed live SVG/PNG Hackatime activity heatmaps or animated snake graphs for your GitHub README, profile, or website.';
	const MAX_LOADED_CACHE = 50;

	const localTimezone = Intl.DateTimeFormat().resolvedOptions().timeZone;
	const schemaDefaults = {
		...v.getDefaults(HeatmapSettingsSchema),
		ranges: v.getDefaults(RangesObjectSchema)
	};
	const defaultOutput = v.parse(HeatmapSettingsSchema, schemaDefaults);

	const defaultCellSize = (type: GraphType) =>
		type === 'snake' ? SNAKE_DEFAULT_CELL_SIZE : defaultOutput.cellSize;
	const paramOrDefault = (value: string | null, fallback: string) => value?.trim() || fallback;
	const isFixedTheme = (value: string | null): value is FixedTheme =>
		FIXED_THEMES.includes(value as FixedTheme);
	const formatRanges = (ranges: HeatmapSettingsOutput['ranges']) =>
		`${ranges.high},${ranges.mid},${ranges.low}`;

	const matchesDefaults = (current: unknown, defaults: Record<string, unknown>): boolean =>
		typeof current === 'object' &&
		current !== null &&
		Object.entries(defaults).every(([key, value]) => {
			const next = (current as Record<string, unknown>)[key];
			return value && typeof value === 'object'
				? matchesDefaults(next, value as Record<string, unknown>)
				: next === value;
		});

	function stripHandlers(props: FieldElementProps) {
		const { oninput: _oninput, onchange: _onchange, ...rest } = props;
		return rest;
	}

	function stripSelectHandlers(props: FieldElementProps) {
		const { name: _name, oninput: _oninput, onchange: _onchange, ...rest } = props;
		return rest;
	}

	const initialParams = page.url.searchParams;
	const themeParam = initialParams.get('theme');
	const initialGraphType: GraphType =
		initialParams.get('type') === 'snake' || page.url.pathname.endsWith('/snake')
			? 'snake'
			: schemaDefaults.graphType;
	const initialFixedTheme = isFixedTheme(themeParam) ? themeParam : undefined;
	const initialYear = initialParams.get('year')?.trim() ?? '';
	const initialYearMode: YearMode =
		initialYear.toLowerCase() === 'current'
			? 'current'
			: initialYear
				? 'custom'
				: schemaDefaults.yearMode;

	const rawRanges = initialParams.get('ranges')?.trim();
	const rangeParts = rawRanges ? rawRanges.split(',').map((part) => part.trim()) : null;
	const initialRanges = rangeParts
		? { high: rangeParts[0] ?? '', mid: rangeParts[1] ?? '', low: rangeParts[2] ?? '' }
		: schemaDefaults.ranges;

	const initialInput: HeatmapSettingsInput = {
		...schemaDefaults,
		graphType: initialGraphType,
		format: initialParams.get('format') === 'png' ? 'png' : schemaDefaults.format,
		id: paramOrDefault(initialParams.get('id'), schemaDefaults.id),
		yearMode: initialYearMode,
		customYear: initialYearMode === 'custom' ? initialYear : schemaDefaults.customYear,
		themeMode: initialFixedTheme ? 'fixed' : schemaDefaults.themeMode,
		palette: themeParam?.startsWith('catppuccin') ? 'catppuccin' : schemaDefaults.palette,
		fixedTheme: initialFixedTheme ?? schemaDefaults.fixedTheme,
		timezone: paramOrDefault(initialParams.get('timezone'), schemaDefaults.timezone),
		cellSize: paramOrDefault(
			initialParams.get('cell_size'),
			defaultCellSize(initialGraphType).toString()
		),
		padding: paramOrDefault(initialParams.get('padding'), schemaDefaults.padding),
		rounding: paramOrDefault(initialParams.get('rounding'), schemaDefaults.rounding),
		labels: initialParams.get('labels') === 'true',
		ranges: initialRanges,
		dotSize: paramOrDefault(initialParams.get('dot_size'), schemaDefaults.dotSize),
		speed: paramOrDefault(initialParams.get('speed'), schemaDefaults.speed),
		snakeColor: paramOrDefault(initialParams.get('snake_color'), schemaDefaults.snakeColor)
	};

	const settingsForm = createForm({
		schema: HeatmapSettingsSchema,
		initialInput,
		validate: 'initial',
		revalidate: 'input'
	});

	let pageTheme = $derived<PageTheme>(mode.current === 'dark' ? 'dark' : 'light');
	let previewThemeOverride = $state<PageTheme | null>(null);
	let previewTheme = $derived<PageTheme>(previewThemeOverride ?? pageTheme);

	let values = $derived(getInput(settingsForm));
	let isDefault = $derived(matchesDefaults(values, schemaDefaults));
	let parsedSettings = $derived(v.safeParse(HeatmapSettingsSchema, values));
	let validSettings = $derived(parsedSettings.success ? parsedSettings.output : null);
	let formErrors = $derived(
		parsedSettings.success ? [] : extractValidationErrors(parsedSettings.issues, BUILDER_FIELD_META)
	);

	let preview = $state.raw<PreviewSlot>({ status: 'idle', url: '' });

	// Non-reactive bookkeeping variables.
	const loadedUrls = new Set<string>();
	let previewRevision = 0;
	let debounceTimer: ReturnType<typeof setTimeout> | undefined;
	let hasRequestedInitial = false;

	function rememberLoaded(url: string) {
		if (loadedUrls.size >= MAX_LOADED_CACHE) {
			const oldest = loadedUrls.values().next().value;
			if (oldest) loadedUrls.delete(oldest);
		}
		loadedUrls.add(url);
	}

	function resolveTheme(settings: HeatmapSettingsOutput, systemTheme: PageTheme): FixedTheme {
		if (settings.themeMode === 'fixed') return settings.fixedTheme;
		if (settings.palette === 'catppuccin') {
			return systemTheme === 'dark' ? 'catppuccin_dark' : 'catppuccin_light';
		}
		return systemTheme;
	}

	function resolveThemeParam(settings: HeatmapSettingsOutput): string {
		if (settings.themeMode === 'fixed') return settings.fixedTheme;
		return settings.palette === 'catppuccin' ? 'catppuccin' : 'auto';
	}

	function buildSettingParams(settings: HeatmapSettingsOutput): URLSearchParams {
		const params = new URLSearchParams();
		const timezone = settings.useAutoTimezone ? localTimezone : settings.timezone;

		params.set('timezone', timezone);
		if (settings.yearMode === 'current') params.set('year', 'current');
		else if (settings.yearMode === 'custom') params.set('year', settings.customYear.toString());

		if (settings.graphType === 'snake') {
			if (settings.cellSize !== defaultCellSize('snake')) {
				params.set('cell_size', settings.cellSize.toString());
			}
			if (settings.dotSize !== defaultOutput.dotSize) {
				params.set('dot_size', settings.dotSize.toString());
			}
			if (settings.speed !== defaultOutput.speed) params.set('speed', settings.speed.toString());
			if (settings.snakeColor !== defaultOutput.snakeColor) {
				params.set('snake_color', settings.snakeColor);
			}
		} else {
			if (settings.format === 'png') params.set('format', 'png');
			if (settings.cellSize !== defaultOutput.cellSize) {
				params.set('cell_size', settings.cellSize.toString());
			}
			if (settings.padding !== defaultOutput.padding) {
				params.set('padding', settings.padding.toString());
			}
			if (settings.rounding !== defaultOutput.rounding) {
				params.set('rounding', settings.rounding.toString());
			}
			if (settings.labels) params.set('labels', 'true');
		}

		const rangesParam = formatRanges(settings.ranges);
		if (rangesParam !== formatRanges(defaultOutput.ranges)) params.set('ranges', rangesParam);
		return params;
	}

	function buildApiUrl(settings: HeatmapSettingsOutput, themeOverride: FixedTheme): string {
		const params = buildSettingParams(settings);
		params.set('id', settings.id);
		params.set('theme', themeOverride);
		return `${settings.graphType === 'snake' ? `${API_ORIGIN}/snake` : API_ORIGIN}?${params.toString()}`;
	}

	function buildViewerUrl(settings: HeatmapSettingsOutput, adaptive = false): string {
		const params = buildSettingParams(settings);
		params.set('id', settings.id);
		params.set(
			'theme',
			adaptive ? resolveThemeParam(settings) : resolveTheme(settings, previewTheme)
		);
		if (settings.graphType === 'snake') params.set('type', 'snake');
		return `/view?${params.toString()}`;
	}

	function buildShareSearch(settings: HeatmapSettingsOutput): string {
		if (!settings.id.trim()) return '';
		const params = new URLSearchParams();
		if (settings.graphType !== defaultOutput.graphType) params.set('type', settings.graphType);
		if (settings.id !== defaultOutput.id) params.set('id', settings.id);
		if (settings.themeMode === 'fixed') params.set('theme', settings.fixedTheme);
		else if (settings.palette !== defaultOutput.palette) params.set('theme', settings.palette);

		for (const [key, value] of buildSettingParams(settings)) params.set(key, value);
		const query = params.toString();
		return query ? `?${query}` : '';
	}

	function buildEmbedCode(settings: HeatmapSettingsOutput): string {
		const alt =
			settings.graphType === 'snake' ? 'Hackatime snake animation' : 'Hackatime activity heatmap';
		const image = (src: string) => `<img alt="${alt}" src="${src}">`;
		const absoluteViewerUrl = new URL(buildViewerUrl(settings, true), page.url.origin).toString();

		if (settings.themeMode === 'adaptive') {
			const lightUrl = buildApiUrl(settings, resolveTheme(settings, 'light'));
			const darkUrl = buildApiUrl(settings, resolveTheme(settings, 'dark'));
			const picture = `<picture>\n  <source media="(prefers-color-scheme: dark)" srcset="${darkUrl}">\n  ${image(lightUrl)}\n</picture>`;
			return settings.graphType === 'snake'
				? picture
				: `<a href="${absoluteViewerUrl}" title="View daily activity details">\n  ${picture}\n</a>`;
		}

		const imageUrl = buildApiUrl(settings, settings.fixedTheme);
		return settings.graphType === 'snake'
			? image(imageUrl)
			: `<a href="${absoluteViewerUrl}" title="View daily activity details">\n  ${image(imageUrl)}\n</a>`;
	}

	let currentPreviewUrl = $derived(
		validSettings?.id.trim()
			? buildApiUrl(validSettings, resolveTheme(validSettings, previewTheme))
			: ''
	);
	let viewerUrl = $derived(validSettings?.id.trim() ? buildViewerUrl(validSettings) : '');
	let absoluteViewerUrl = $derived(viewerUrl ? new URL(viewerUrl, page.url.origin).toString() : '');
	let shareSearch = $derived(validSettings?.id.trim() ? buildShareSearch(validSettings) : '');
	let embedCode = $derived(validSettings?.id.trim() ? buildEmbedCode(validSettings) : '');

	let activeGraphType = $derived<GraphType>(validSettings?.graphType ?? values.graphType ?? 'heatmap');
	let previewStatus = $derived.by<PreviewStatus>(() => {
		if (!validSettings || !validSettings.id.trim()) return 'invalid';
		if (preview.status === 'idle' || preview.url !== currentPreviewUrl) return 'debouncing';
		return preview.status;
	});
	let isReady = $derived(previewStatus === 'ready' && Boolean(validSettings));
	let isUpdating = $derived(previewStatus === 'debouncing' || previewStatus === 'loading');

	function syncShareUrl(nextSearch: string) {
		const currentUrl = page.shallow?.url ?? page.url;
		if (currentUrl.search !== nextSearch) {
			const nextUrl = new URL(currentUrl.href);
			nextUrl.search = nextSearch;
			void goto(nextUrl, { shallow: true, replace: true });
		}
	}

	function prefetchOppositeTheme(settings: HeatmapSettingsOutput, loadedTheme: PageTheme) {
		if (settings.themeMode !== 'adaptive') return;
		const otherTheme: PageTheme = loadedTheme === 'dark' ? 'light' : 'dark';
		const otherUrl = buildApiUrl(settings, resolveTheme(settings, otherTheme));
		if (loadedUrls.has(otherUrl)) return;
		const img = new Image();
		img.onload = () => rememberLoaded(otherUrl);
		img.src = otherUrl;
	}

	function startFetch(url: string, force = false) {
		if (!force && loadedUrls.has(url)) {
			preview = { status: 'ready', url };
			return;
		}
		if (!force && preview.url === url && preview.status === 'loading') return;

		if (force) loadedUrls.delete(url);
		previewRevision += 1;
		preview = { status: 'loading', url, revision: previewRevision };
	}

	function switchPreviewTheme(next: PageTheme) {
		if (next === previewTheme) return;
		previewThemeOverride = next;
		if (validSettings?.themeMode !== 'adaptive') return;

		clearTimeout(debounceTimer);
		startFetch(buildApiUrl(validSettings, resolveTheme(validSettings, next)));
	}

	$effect(() => {
		const url = currentPreviewUrl;
		const nextSearch = shareSearch;
		if (!url) return;

		if (loadedUrls.has(url)) {
			clearTimeout(debounceTimer);
			if (untrack(() => preview.url !== url || preview.status !== 'ready')) {
				preview = { status: 'ready', url };
			}
			syncShareUrl(nextSearch);
			return;
		}

		const isCurrent = untrack(
			() => preview.url === url && (preview.status === 'ready' || preview.status === 'loading')
		);
		if (isCurrent) {
			if (untrack(() => preview.status === 'ready')) syncShareUrl(nextSearch);
			return;
		}

		const delay = hasRequestedInitial ? 300 : 0;
		hasRequestedInitial = true;

		debounceTimer = setTimeout(() => {
			startFetch(url);
			syncShareUrl(nextSearch);
		}, delay);

		return () => clearTimeout(debounceTimer);
	});

	function ensureValidField(path: ResettableField, fallback: string) {
		if (!isValid(settingsForm, { path: [path] })) {
			setInput(settingsForm, { path: [path], input: fallback });
		}
	}

	function setGraphType(nextType: GraphType) {
		if (nextType === values.graphType) return;

		if (nextType === 'snake') {
			ensureValidField('padding', schemaDefaults.padding);
			ensureValidField('rounding', schemaDefaults.rounding);
		} else {
			ensureValidField('dotSize', schemaDefaults.dotSize);
			ensureValidField('speed', schemaDefaults.speed);
			ensureValidField('snakeColor', schemaDefaults.snakeColor);
		}

		setInput(settingsForm, { path: ['graphType'], input: nextType });
		setInput(settingsForm, { path: ['cellSize'], input: defaultCellSize(nextType).toString() });
	}

	function resetSettings() {
		previewThemeOverride = null;
		reset(settingsForm, { initialInput: schemaDefaults });
	}

	function focusField(elementId: string) {
		const element = document.getElementById(elementId);
		if (!element) return;
		element.scrollIntoView({ behavior: 'smooth', block: 'center' });
		element.focus({ preventScroll: true });
	}

	function retryPreview() {
		if (!validSettings) return;
		clearTimeout(debounceTimer);
		startFetch(currentPreviewUrl, true);
		syncShareUrl(shareSearch);
	}

	const handleSubmit: SubmitHandler<typeof HeatmapSettingsSchema> = (output) => {
		if (!output.id.trim()) return;
		clearTimeout(debounceTimer);
		startFetch(buildApiUrl(output, resolveTheme(output, previewTheme)), true);
		syncShareUrl(buildShareSearch(output));
	};

	function imageLoaded(url: string, revision: number) {
		if (preview.status !== 'loading' || preview.url !== url || preview.revision !== revision) return;
		rememberLoaded(url);
		preview = { status: 'ready', url };
		if (validSettings && currentPreviewUrl === url) {
			prefetchOppositeTheme(validSettings, previewTheme);
		}
	}

	function imageFailed(url: string, revision: number) {
		if (preview.status !== 'loading' || preview.url !== url || preview.revision !== revision) return;
		preview = { status: 'error', url };
	}

	const canonicalUrl = $derived(new URL('/', page.url.origin).toString());
	const jsonLd = $derived({
		'@context': 'https://schema.org',
		'@type': 'WebApplication',
		name: SITE_NAME,
		url: canonicalUrl,
		description: SEO_DESCRIPTION,
		applicationCategory: 'DeveloperApplication',
		operatingSystem: 'Any',
		author: { '@type': 'Person', name: AUTHOR_NAME, url: AUTHOR_URL },
		isBasedOn: ORIGINAL_REPO_URL,
		offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' }
	});
</script>

{#snippet preloadImage(url: string, revision: number)}
	{#key revision}
		<img
			src={url}
			alt=""
			aria-hidden="true"
			class="hidden"
			onload={() => imageLoaded(url, revision)}
			onerror={() => imageFailed(url, revision)}
		/>
	{/key}
{/snippet}

{#snippet inputControl(
	id: string,
	label: string,
	props: FieldElementProps,
	value: string | undefined,
	errors: [string, ...string[]] | null,
	options?: InputOptions
)}
	<Field.Field class={options?.class} data-invalid={errors ? true : undefined}>
		<Field.Label for={id}>{label}</Field.Label>
		<Input
			{...props}
			{id}
			type={options?.type}
			min={options?.min}
			max={options?.max}
			step={options?.step}
			placeholder={options?.placeholder}
			readonly={options?.readonly}
			autocomplete={options?.autocomplete}
			spellcheck={options?.spellcheck}
			{value}
			class={options?.type === 'color' ? 'cursor-pointer p-1' : undefined}
			aria-invalid={!!errors}
			aria-errormessage={errors ? `${id}-error` : undefined}
		/>
		{#if errors}
			<Field.Error id={`${id}-error`}>{errors[0]}</Field.Error>
		{/if}
	</Field.Field>
{/snippet}

{#snippet selectControl(
	id: string,
	label: string,
	options: SelectOption[],
	placeholder: string,
	props: FieldElementProps,
	value: string | undefined,
	onValueChange: (value: string) => void
)}
	<Field.Field>
		<Field.Label for={id}>{label}</Field.Label>
		<Select.Root
			type="single"
			name={props.name}
			items={options}
			{value}
			onValueChange={(next) => {
				if (next) onValueChange(next);
			}}
		>
			<Select.Trigger {...stripSelectHandlers(props)} {id} class="w-full">
				<Select.Value {placeholder} />
			</Select.Trigger>
			<Select.Content>
				<Select.Group>
					{#each options as option (option.value)}
						<Select.Item value={option.value} label={option.label}>{option.label}</Select.Item>
					{/each}
				</Select.Group>
			</Select.Content>
		</Select.Root>
	</Field.Field>
{/snippet}

{#snippet checkboxControl(
	id: string,
	label: string,
	props: FieldElementProps,
	checked: boolean | undefined,
	onCheckedChange: (checked: boolean) => void,
	className?: string
)}
	<Field.Field orientation="horizontal" class={className}>
		<Checkbox {...stripHandlers(props)} {id} checked={checked ?? false} {onCheckedChange} />
		<Field.Label for={id} class="font-normal">{label}</Field.Label>
	</Field.Field>
{/snippet}

<svelte:head>
	<title>{SEO_TITLE}</title>
	<meta name="description" content={SEO_DESCRIPTION} />
	<meta name="robots" content="index, follow" />
	<link rel="canonical" href={canonicalUrl} />
	<meta property="og:type" content="website" />
	<meta property="og:title" content={SEO_TITLE} />
	<meta property="og:description" content={SEO_DESCRIPTION} />
	<meta property="og:url" content={canonicalUrl} />
	<meta name="twitter:card" content="summary" />
	<meta name="twitter:title" content={SEO_TITLE} />
	<meta name="twitter:description" content={SEO_DESCRIPTION} />
	{@html `<script type="application/ld+json">${JSON.stringify(jsonLd).replace(/</g, '\\u003c')}<\/script>`}
</svelte:head>

<main class="mx-auto flex max-w-6xl flex-col gap-6 px-4 py-6 sm:px-6">
	<section class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight sm:text-3xl">{SITE_NAME} Builder</h1>
		<p class="text-sm text-muted-foreground">
			Customize an activity heatmap or animated snake graph and copy ready-to-embed HTML.
		</p>
	</section>

	<div class="grid gap-6 lg:grid-cols-12">
		<Card.Root class="lg:col-span-5">
			<Card.Header>
				<Card.Title>Settings</Card.Title>
				<Card.Description>Changes preview automatically once valid.</Card.Description>
			</Card.Header>
			<Card.Content>
				<Form of={settingsForm} onsubmit={handleSubmit}>
					<Field.Group class="gap-5">
						<FormField of={settingsForm} path={['graphType']}>
							{#snippet children(field)}
								<Field.Set>
									<Field.Legend variant="label">Format</Field.Legend>
									<ToggleGroup.Root
										type="single"
										variant="outline"
										value={field.input}
										onValueChange={(value) => {
											if (value === 'heatmap' || value === 'snake') setGraphType(value);
										}}
										class="w-full"
										aria-label="Format"
									>
										<ToggleGroup.Item value="heatmap" class="flex-1">Heatmap</ToggleGroup.Item>
										<ToggleGroup.Item value="snake" class="flex-1">Snake</ToggleGroup.Item>
									</ToggleGroup.Root>
								</Field.Set>
							{/snippet}
						</FormField>

						<FormField of={settingsForm} path={['id']}>
							{#snippet children(field)}
								{@render inputControl('user-id', 'Hackatime ID', field.props, field.input, field.errors, {
									autocomplete: 'off',
									spellcheck: false,
									placeholder: 'Username or ID'
								})}
							{/snippet}
						</FormField>

						<Field.Group class={values.yearMode === 'custom' ? 'grid gap-4 sm:grid-cols-2' : 'grid gap-4'}>
							<FormField of={settingsForm} path={['yearMode']}>
								{#snippet children(field)}
									{@render selectControl(
										'year-mode',
										'Time window',
										YEAR_OPTIONS,
										'Choose a time window',
										field.props,
										field.input,
										(value) => {
											if (value !== 'custom') ensureValidField('customYear', schemaDefaults.customYear);
											field.onInput(value as YearMode);
										}
									)}
								{/snippet}
							</FormField>

							{#if values.yearMode === 'custom'}
								<FormField of={settingsForm} path={['customYear']}>
									{#snippet children(field)}
										{@render inputControl('custom-year', 'Year', field.props, field.input, field.errors, {
											type: 'number',
											min: 2010,
											max: 2100
										})}
									{/snippet}
								</FormField>
							{/if}
						</Field.Group>

						<Field.Group class="grid gap-4 sm:grid-cols-2">
							<FormField of={settingsForm} path={['themeMode']}>
								{#snippet children(field)}
									{@render selectControl(
										'theme-mode',
										'Theme',
										THEME_OPTIONS,
										'Choose theme behavior',
										field.props,
										field.input,
										(value) => field.onInput(value as ThemeMode)
									)}
								{/snippet}
							</FormField>

							{#if values.themeMode === 'adaptive'}
								<FormField of={settingsForm} path={['palette']}>
									{#snippet children(field)}
										{@render selectControl(
											'palette',
											'Palette',
											ADAPTIVE_PALETTE_OPTIONS,
											'Choose a palette',
											field.props,
											field.input,
											(value) => field.onInput(value as Palette)
										)}
									{/snippet}
								</FormField>
							{:else}
								<FormField of={settingsForm} path={['fixedTheme']}>
									{#snippet children(field)}
										{@render selectControl(
											'palette',
											'Palette',
											FIXED_PALETTE_OPTIONS,
											'Choose a palette',
											field.props,
											field.input,
											(value) => field.onInput(value as FixedTheme)
										)}
									{/snippet}
								</FormField>
							{/if}
						</Field.Group>

						<Separator />

						<Field.Set>
							<Field.Legend variant="label">Display</Field.Legend>
							<Field.Group class="grid gap-4 sm:grid-cols-2">
								<FormField of={settingsForm} path={['timezone']}>
									{#snippet children(field)}
										{@render inputControl(
											'timezone',
											'Timezone',
											field.props,
											values.useAutoTimezone ? localTimezone : field.input,
											field.errors,
											{ readonly: values.useAutoTimezone, class: 'sm:col-span-2' }
										)}
									{/snippet}
								</FormField>

								<FormField of={settingsForm} path={['useAutoTimezone']}>
									{#snippet children(field)}
										{@render checkboxControl(
											'auto-timezone',
											'Use local timezone',
											field.props,
											field.input,
											(checked) => {
												if (checked) ensureValidField('timezone', schemaDefaults.timezone);
												field.onInput(checked);
											},
											'sm:col-span-2'
										)}
									{/snippet}
								</FormField>

								<FormField of={settingsForm} path={['cellSize']}>
									{#snippet children(field)}
										{@render inputControl('cell-size', 'Cell size (px)', field.props, field.input, field.errors, {
											type: 'number',
											min: 1,
											max: 50
										})}
									{/snippet}
								</FormField>

								{#if values.graphType === 'heatmap'}
									<FormField of={settingsForm} path={['padding']}>
										{#snippet children(field)}
											{@render inputControl('cell-gap', 'Cell gap (px)', field.props, field.input, field.errors, {
												type: 'number',
												min: 0,
												max: 20
											})}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['rounding']}>
										{#snippet children(field)}
											{@render inputControl(
												'rounding',
												'Corner rounding (%)',
												field.props,
												field.input,
												field.errors,
												{ type: 'number', min: 0, max: 100, class: 'sm:col-span-2' }
											)}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['format']}>
										{#snippet children(field)}
											{@render selectControl(
											'output-format',
											'Image format',
											OUTPUT_FORMAT_OPTIONS,
											'Choose an image format',
											field.props,
											field.input,
											(value) => field.onInput(value as OutputFormat)
											)}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['labels']}>
										{#snippet children(field)}
											{@render checkboxControl(
												'labels',
												'Show labels',
												field.props,
												field.input,
												(checked) => field.onInput(checked),
												'sm:col-span-2'
											)}
										{/snippet}
									</FormField>
								{:else}
									<FormField of={settingsForm} path={['dotSize']}>
										{#snippet children(field)}
											{@render inputControl('dot-size', 'Dot size (px)', field.props, field.input, field.errors, {
												type: 'number',
												min: 1,
												max: 40
											})}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['speed']}>
										{#snippet children(field)}
											{@render inputControl('speed', 'Step speed (ms)', field.props, field.input, field.errors, {
												type: 'number',
												min: 20,
												max: 1000,
												step: 10
											})}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['snakeColor']}>
										{#snippet children(field)}
											{@render inputControl('snake-color', 'Snake color', field.props, field.input, field.errors, {
												type: 'color'
											})}
										{/snippet}
									</FormField>
								{/if}
							</Field.Group>
						</Field.Set>

						<Field.Set>
							<Field.Legend variant="label">Activity thresholds (%)</Field.Legend>
							<Field.Description>
								Set the percentage cutoff for each color level (Low &lt; Medium &lt; High).
							</Field.Description>
							<Field.Group class="grid grid-cols-3 gap-3">
								<FormField of={settingsForm} path={['ranges', 'low']}>
									{#snippet children(field)}
										{@render inputControl('range-low', 'Low', field.props, field.input, field.errors, {
											type: 'number',
											min: 1,
											max: 98
										})}
									{/snippet}
								</FormField>

								<FormField of={settingsForm} path={['ranges', 'mid']}>
									{#snippet children(field)}
										{@render inputControl('range-mid', 'Medium', field.props, field.input, field.errors, {
											type: 'number',
											min: 2,
											max: 99
										})}
									{/snippet}
								</FormField>

								<FormField of={settingsForm} path={['ranges', 'high']}>
									{#snippet children(field)}
										{@render inputControl('range-high', 'High', field.props, field.input, field.errors, {
											type: 'number',
											min: 3,
											max: 100
										})}
									{/snippet}
								</FormField>
							</Field.Group>
						</Field.Set>

						<div class="flex gap-2">
							<Button type="button" variant="outline" onclick={resetSettings} disabled={isDefault}>
								Reset
							</Button>
						<Button type="submit" disabled={!validSettings?.id.trim()} class="flex-1">
								<IconRefresh data-icon="inline-start" />
								Refresh preview
							</Button>
						</div>
					</Field.Group>
				</Form>
			</Card.Content>
		</Card.Root>

		<div class="grid min-w-0 content-start gap-6 lg:col-span-7">
			<Card.Root aria-busy={isUpdating}>
				<Card.Header>
					<Card.Title>Preview</Card.Title>
					<Card.Description>
						{#if previewStatus === 'invalid'}
							Paused until settings errors are fixed.
						{:else if previewStatus === 'debouncing'}
							Waiting to apply your changes…
						{:else if previewStatus === 'loading'}
							Loading preview from Hackatime…
						{:else if previewStatus === 'error'}
							Unable to load preview for these settings.
						{:else if values.themeMode === 'fixed'}
							Fixed theme on a {previewTheme} background.
						{:else}
							Showing {previewTheme} mode preview.
						{/if}
					</Card.Description>
					<Card.Action>
						<ToggleGroup.Root
							type="single"
							variant="outline"
							size="sm"
							value={previewTheme}
							onValueChange={(value) => {
								if (value === 'light' || value === 'dark') switchPreviewTheme(value);
							}}
							aria-label="Preview theme"
						>
							<ToggleGroup.Item value="light" aria-label="Preview light mode" title="Light preview">
								<IconSun />
								<span class="hidden sm:inline">Light</span>
							</ToggleGroup.Item>
							<ToggleGroup.Item value="dark" aria-label="Preview dark mode" title="Dark preview">
								<IconMoon />
								<span class="hidden sm:inline">Dark</span>
							</ToggleGroup.Item>
						</ToggleGroup.Root>
					</Card.Action>
				</Card.Header>
				<Card.Content>
					<ActivityPreview
						status={previewStatus}
						graphType={activeGraphType}
						theme={previewTheme}
						imageUrl={preview.status === 'ready' ? preview.url : ''}
						alt={activeGraphType === 'snake'
							? 'Animated coding activity snake preview'
							: 'Coding activity heatmap preview'}
						href={isReady && activeGraphType === 'heatmap' ? viewerUrl : undefined}
						linkTitle="Open detailed activity stats"
						loadingText={previewStatus === 'debouncing' ? 'Updating preview…' : 'Rendering image…'}
						errorTitle={previewStatus === 'invalid'
							? validSettings && !validSettings.id.trim()
								? 'Enter a Hackatime ID to preview'
								: `Fix ${formErrors.length} ${formErrors.length === 1 ? 'setting' : 'settings'} to preview`
							: 'Preview unavailable'}
						errorDescription={previewStatus === 'invalid'
							? 'The preview is hidden while there are invalid inputs.'
							: 'Check that the Hackatime ID exists and has public stats enabled, then try again.'}
						onRetry={previewStatus === 'error' ? retryPreview : undefined}
					>
						{#if previewStatus === 'invalid' && formErrors.length}
							<ValidationErrorList errors={formErrors} onFocus={focusField} />
						{/if}
					</ActivityPreview>

					{#if preview.status === 'loading' && validSettings}
						{@render preloadImage(preview.url, preview.revision)}
					{/if}
				</Card.Content>
				<Card.Footer class="flex flex-wrap gap-2">
					{#if isReady}
						<Button href={viewerUrl}>View stats</Button>
					{:else}
						<Button disabled>View stats</Button>
					{/if}
					<CopyButton
						text={absoluteViewerUrl}
						label="Copy link"
						copiedLabel="Link copied"
						failedLabel="Copy failed"
						disabled={!isReady}
					/>
				</Card.Footer>
			</Card.Root>

			<Card.Root>
				<Card.Header>
					<Card.Title>Embed code</Card.Title>
					<Card.Description>
						{#if previewStatus === 'invalid'}
							Hidden until all settings are valid.
						{:else if previewStatus === 'error'}
							Hidden because the preview could not load.
						{:else}
							Paste this HTML into a README or website.
						{/if}
					</Card.Description>
				</Card.Header>
				<Card.Content>
					{#if previewStatus === 'invalid'}
						<div class="rounded-md border border-dashed p-4 text-sm text-muted-foreground">
							Fix the highlighted settings errors above to generate embed code.
						</div>
					{:else if previewStatus === 'error'}
						<div class="rounded-md border border-dashed p-4 text-sm text-muted-foreground">
							Verify your Hackatime ID and retry the preview to generate a working embed snippet.
						</div>
					{:else if embedCode}
						<CodeSnippet code={embedCode} class="w-full" />
					{/if}
				</Card.Content>
			</Card.Root>
		</div>
	</div>
</main>
