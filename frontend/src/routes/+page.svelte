<script lang="ts">
	import { untrack } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { mode } from 'mode-watcher';
	import {
		createForm,
		Field as FormField,
		Form,
		getDeepErrorEntries,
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
	import CodeSnippet, { type SnippetTab } from '#lib/components/CodeSnippet.svelte';
	import CopyButton from '#lib/components/CopyButton.svelte';
	import PaletteSwatches from '#lib/components/PaletteSwatches.svelte';
	import ValidationErrorList from '#lib/components/ValidationErrorList.svelte';
	import * as Field from '#lib/components/ui/field/index.js';
	import * as Select from '#lib/components/ui/select/index.js';
	import * as ToggleGroup from '#lib/components/ui/toggle-group/index.js';
	import { Button } from '#lib/components/ui/button/index.js';
	import { Checkbox } from '#lib/components/ui/checkbox/index.js';
	import { Input } from '#lib/components/ui/input/index.js';
	import {
		API_ORIGIN,
		AUTHOR_NAME,
		AUTHOR_URL,
		ORIGINAL_REPO_URL,
		SITE_NAME
	} from '#lib/config.js';
	import { ADAPTIVE_PALETTE_VISUALS, FIXED_PALETTE_VISUALS } from '#lib/palettes.js';
	import {
		BUILDER_FIELD_META,
		DEFAULT_SAMPLE_ID,
		FIXED_THEMES,
		HeatmapSettingsSchema,
		RangesObjectSchema,
		SNAKE_DEFAULT_CELL_SIZE,
		type FixedTheme,
		type GraphType,
		type HeatmapSettingsInput,
		type HeatmapSettingsOutput,
		type OutputFormat,
		type Palette,
		type ThemeMode,
		type ValidationErrorItem,
		type YearMode
	} from '#lib/schemas/heatmap-settings.js';
	import IconAdjustmentsHorizontal from '@tabler/icons-svelte/icons/adjustments-horizontal';
	import IconChartBar from '@tabler/icons-svelte/icons/chart-bar';
	import IconChevronDown from '@tabler/icons-svelte/icons/chevron-down';
	import IconExternalLink from '@tabler/icons-svelte/icons/external-link';
	import IconMoon from '@tabler/icons-svelte/icons/moon';
	import IconRefresh from '@tabler/icons-svelte/icons/refresh';
	import IconRotateClockwise from '@tabler/icons-svelte/icons/rotate-clockwise';
	import IconSun from '@tabler/icons-svelte/icons/sun';

	type PageTheme = 'light' | 'dark';
	type PreviewStatus = 'invalid' | 'debouncing' | 'loading' | 'ready' | 'error';
	type PreviewSlot =
		| { status: 'idle'; url: ''; lastUrl: string; lastRevision: number }
		| { status: 'loading'; url: string; lastUrl: string; lastRevision: number; revision: number }
		| { status: 'ready'; url: string; lastUrl: string; lastRevision: number }
		| { status: 'error'; url: string; lastUrl: string; lastRevision: number };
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
		inputClass?: string;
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
		{ value: 'adaptive', label: 'Auto (viewer theme)' },
		{ value: 'fixed', label: 'Fixed theme' }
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

	const ADVANCED_ERROR_KEYS = new Set([
		'timezone',
		'cellSize',
		'padding',
		'rounding',
		'dotSize',
		'speed',
		'snakeColor',
		'ranges.low',
		'ranges.mid',
		'ranges.high'
	]);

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

	const hasExplicitId = initialParams.has('id');
	const initialId = hasExplicitId ? (initialParams.get('id')?.trim() ?? '') : DEFAULT_SAMPLE_ID;

	const initialInput: HeatmapSettingsInput = {
		...schemaDefaults,
		graphType: initialGraphType,
		format: initialParams.get('format') === 'png' ? 'png' : schemaDefaults.format,
		id: initialId,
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

	// Auto-expand Advanced if the incoming URL sets non-default advanced values.
	const hasInitialAdvancedOverrides = Boolean(
		initialParams.get('timezone') ||
		initialParams.get('cell_size') ||
		initialParams.get('padding') ||
		initialParams.get('rounding') ||
		initialParams.get('format') ||
		initialParams.get('labels') ||
		initialParams.get('dot_size') ||
		initialParams.get('speed') ||
		initialParams.get('snake_color') ||
		initialParams.get('ranges')
	);
	let advancedOpen = $state(hasInitialAdvancedOverrides);
	let activeSnippetTab = $state('html');

	let values = $derived(getInput(settingsForm));
	let isDefault = $derived(matchesDefaults(values, { ...schemaDefaults, id: DEFAULT_SAMPLE_ID }));
	let formErrors = $derived.by<ValidationErrorItem[]>(() => {
		const seen = new Set<string>();
		const items: ValidationErrorItem[] = [];
		for (const entry of getDeepErrorEntries(settingsForm)) {
			const path = entry.path.map(String).join('.');
			if (seen.has(path)) continue;
			seen.add(path);
			const meta = BUILDER_FIELD_META[path];
			items.push({
				key: path || entry.errors[0],
				label: meta?.label ?? 'Setting',
				elementId: meta?.id,
				message: entry.errors[0]
			});
		}
		return items;
	});
	let validSettings = $derived.by(() => {
		if (formErrors.length > 0) return null;
		const parsed = v.safeParse(HeatmapSettingsSchema, values);
		return parsed.success ? parsed.output : null;
	});
	let advancedErrorCount = $derived(
		formErrors.filter((error) => ADVANCED_ERROR_KEYS.has(error.key)).length
	);

	let preview = $state.raw<PreviewSlot>({ status: 'idle', url: '', lastUrl: '', lastRevision: 0 });

	// Non-reactive bookkeeping variables.
	const loadedUrls = new Set<string>();
	let previewRevision = 0;
	let debounceTimer: ReturnType<typeof setTimeout> | undefined;
	let hasRequestedInitial = false;
	let activePrefetch: { url: string; img: HTMLImageElement; controller: AbortController } | null =
		null;

	function cancelPrefetch() {
		if (!activePrefetch) return;
		activePrefetch.controller.abort();
		activePrefetch.img.src = '';
		activePrefetch = null;
	}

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

		if (timezone !== defaultOutput.timezone) params.set('timezone', timezone);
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
		if (settings.id !== DEFAULT_SAMPLE_ID || hasExplicitId) params.set('id', settings.id);
		if (settings.themeMode === 'fixed') params.set('theme', settings.fixedTheme);
		else if (settings.palette !== defaultOutput.palette) params.set('theme', settings.palette);

		for (const [key, value] of buildSettingParams(settings)) params.set(key, value);
		const query = params.toString();
		return query ? `?${query}` : '';
	}

	function buildHtmlEmbed(settings: HeatmapSettingsOutput): string {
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

	function buildMarkdownEmbed(settings: HeatmapSettingsOutput): string {
		const alt =
			settings.graphType === 'snake' ? 'Hackatime snake animation' : 'Hackatime activity heatmap';
		const imageUrl = buildApiUrl(settings, resolveTheme(settings, previewTheme));
		const absoluteViewerUrl = new URL(buildViewerUrl(settings, true), page.url.origin).toString();
		return settings.graphType === 'snake'
			? `![${alt}](${imageUrl})`
			: `[![${alt}](${imageUrl})](${absoluteViewerUrl})`;
	}

	let currentPreviewUrl = $derived(
		validSettings?.id.trim()
			? buildApiUrl(validSettings, resolveTheme(validSettings, previewTheme))
			: ''
	);
	let viewerUrl = $derived(validSettings?.id.trim() ? buildViewerUrl(validSettings) : '');
	let absoluteViewerUrl = $derived(viewerUrl ? new URL(viewerUrl, page.url.origin).toString() : '');
	let shareSearch = $derived(validSettings?.id.trim() ? buildShareSearch(validSettings) : '');
	let snippetTabs = $derived<SnippetTab[]>(
		validSettings?.id.trim()
			? [
					{ id: 'html', label: 'HTML', code: buildHtmlEmbed(validSettings) },
					{ id: 'markdown', label: 'Markdown', code: buildMarkdownEmbed(validSettings) },
					{ id: 'url', label: 'Image URL', code: currentPreviewUrl }
				]
			: []
	);

	let activeGraphType = $derived<GraphType>(
		validSettings?.graphType ?? values.graphType ?? 'heatmap'
	);
	let activePaletteVisual = $derived.by(() => {
		if (values.themeMode === 'fixed') {
			return FIXED_PALETTE_VISUALS[values.fixedTheme ?? 'dark'];
		}
		const group = ADAPTIVE_PALETTE_VISUALS[values.palette ?? 'github'];
		return FIXED_PALETTE_VISUALS[previewTheme === 'dark' ? group.dark : group.light];
	});
	let selectedPaletteColors = $derived.by(() => {
		if (values.themeMode === 'fixed') {
			return FIXED_PALETTE_VISUALS[values.fixedTheme ?? 'dark'].colors;
		}
		const group = ADAPTIVE_PALETTE_VISUALS[values.palette ?? 'github'];
		return FIXED_PALETTE_VISUALS[previewTheme === 'dark' ? group.dark : group.light].colors;
	});
	let selectedPaletteLabel = $derived.by(() => {
		if (values.themeMode === 'fixed') {
			return FIXED_PALETTE_VISUALS[values.fixedTheme ?? 'dark'].label;
		}
		return ADAPTIVE_PALETTE_VISUALS[values.palette ?? 'github'].label;
	});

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
		const saveData = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection
			?.saveData;
		if (saveData) return;

		const otherTheme: PageTheme = loadedTheme === 'dark' ? 'light' : 'dark';
		const otherUrl = buildApiUrl(settings, resolveTheme(settings, otherTheme));
		if (loadedUrls.has(otherUrl) || activePrefetch?.url === otherUrl) return;

		cancelPrefetch();
		const controller = new AbortController();
		const img = new Image();
		img.decoding = 'async';
		activePrefetch = { url: otherUrl, img, controller };
		img.addEventListener(
			'load',
			() => {
				if (activePrefetch?.url !== otherUrl) return;
				rememberLoaded(otherUrl);
				activePrefetch = null;
			},
			{ once: true, signal: controller.signal }
		);
		img.addEventListener(
			'error',
			() => {
				if (activePrefetch?.url !== otherUrl) return;
				activePrefetch = null;
			},
			{ once: true, signal: controller.signal }
		);
		img.src = otherUrl;
	}

	function startFetch(url: string, force = false) {
		cancelPrefetch();
		if (!force && loadedUrls.has(url)) {
			preview = { status: 'ready', url, lastUrl: url, lastRevision: preview.lastRevision };
			return;
		}
		if (!force && preview.url === url && preview.status === 'loading') return;

		if (force) loadedUrls.delete(url);
		previewRevision += 1;
		preview = {
			status: 'loading',
			url,
			lastUrl: preview.lastUrl,
			lastRevision: preview.lastRevision,
			revision: previewRevision
		};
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
				preview = {
					status: 'ready',
					url,
					lastUrl: url,
					lastRevision: untrack(() => preview.lastRevision)
				};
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

		const delay = hasRequestedInitial ? 280 : 0;
		hasRequestedInitial = true;

		if (delay === 0) {
			untrack(() => {
				startFetch(url);
				syncShareUrl(nextSearch);
			});
			return () => cancelPrefetch();
		}

		debounceTimer = setTimeout(() => {
			startFetch(url);
			syncShareUrl(nextSearch);
		}, delay);

		return () => {
			clearTimeout(debounceTimer);
			cancelPrefetch();
		};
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
		reset(settingsForm, { initialInput: { ...schemaDefaults, id: DEFAULT_SAMPLE_ID } });
	}

	function focusField(elementId: string) {
		const isAdvancedField = Array.from(ADVANCED_ERROR_KEYS).some(
			(key) => BUILDER_FIELD_META[key]?.id === elementId
		);
		if (isAdvancedField) advancedOpen = true;
		requestAnimationFrame(() => {
			const element = document.getElementById(elementId);
			if (!element) return;
			element.scrollIntoView({ behavior: 'smooth', block: 'center' });
			element.focus({ preventScroll: true });
		});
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
		if (preview.status !== 'loading' || preview.url !== url || preview.revision !== revision)
			return;
		rememberLoaded(url);
		preview = { status: 'ready', url, lastUrl: url, lastRevision: revision };
		if (validSettings && currentPreviewUrl === url) {
			prefetchOppositeTheme(validSettings, previewTheme);
		}
	}

	function imageFailed(url: string, revision: number) {
		if (preview.status !== 'loading' || preview.url !== url || preview.revision !== revision)
			return;
		preview = {
			status: 'error',
			url,
			lastUrl: preview.lastUrl,
			lastRevision: preview.lastRevision
		};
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

{#snippet inputControl(
	id: string,
	label: string,
	props: FieldElementProps,
	value: string | undefined,
	errors: [string, ...string[]] | null,
	options?: InputOptions
)}
	<Field.Field class={options?.class} data-invalid={errors ? true : undefined}>
		<Field.Label for={id} class="text-xs font-medium text-foreground/90">{label}</Field.Label>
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
			class={options?.type === 'color'
				? 'h-9 cursor-pointer p-1'
				: (options?.inputClass ?? 'h-9 max-sm:text-base')}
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
		<Field.Label for={id} class="text-xs font-medium text-foreground/90">{label}</Field.Label>
		<Select.Root
			type="single"
			name={props.name}
			items={options}
			{value}
			onValueChange={(next) => {
				if (next) onValueChange(next);
			}}
		>
			<Select.Trigger {...stripSelectHandlers(props)} {id} class="h-9 w-full">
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
		<Field.Label for={id} class="text-xs font-normal text-foreground/90">{label}</Field.Label>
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

<main
	class="mx-auto flex w-full max-w-7xl flex-col gap-8 px-4 py-6 sm:px-6 lg:flex-row lg:items-start lg:gap-10 lg:py-8"
>
	<!-- Left control rail -->
	<aside class="w-full shrink-0 lg:w-88 lg:border-r lg:border-border lg:pr-8">
		<div class="mb-6">
			<h1 class="text-lg font-semibold tracking-tight">Graph builder</h1>
			<p class="mt-0.5 text-sm text-muted-foreground">
				Configure your Hackatime graph and copy the embed snippet.
			</p>
		</div>

		<Form of={settingsForm} onsubmit={handleSubmit}>
			<Field.Group class="gap-5">
				<FormField of={settingsForm} path={['graphType']}>
					{#snippet children(field)}
						<Field.Set>
							<Field.Legend variant="label" class="text-xs font-medium text-foreground/90">
								Graph type
							</Field.Legend>
							<ToggleGroup.Root
								type="single"
								variant="outline"
								value={field.input}
								onValueChange={(value) => {
									if (value === 'heatmap' || value === 'snake') setGraphType(value);
								}}
								class="w-full"
								aria-label="Graph type"
							>
								<ToggleGroup.Item value="heatmap" class="h-9 flex-1">Heatmap</ToggleGroup.Item>
								<ToggleGroup.Item value="snake" class="h-9 flex-1">Snake</ToggleGroup.Item>
							</ToggleGroup.Root>
						</Field.Set>
					{/snippet}
				</FormField>

				<FormField of={settingsForm} path={['id']}>
					{#snippet children(field)}
						{@render inputControl(
							'user-id',
							'Hackatime ID',
							field.props,
							field.input,
							field.errors,
							{
								autocomplete: 'off',
								spellcheck: false,
								placeholder: 'Username, numeric ID, or Slack ID',
								inputClass: 'h-9 font-mono text-sm max-sm:text-base'
							}
						)}
					{/snippet}
				</FormField>

				<Field.Group
					class={values.yearMode === 'custom' ? 'grid gap-3.5 sm:grid-cols-2' : 'grid gap-3.5'}
				>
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
								{@render inputControl(
									'custom-year',
									'Year',
									field.props,
									field.input,
									field.errors,
									{
										type: 'number',
										min: 2010,
										max: 2100,
										inputClass: 'h-9 tabular-nums max-sm:text-base'
									}
								)}
							{/snippet}
						</FormField>
					{/if}
				</Field.Group>

				<Field.Group class="grid gap-3.5 border-t border-border pt-5">
					<FormField of={settingsForm} path={['themeMode']}>
						{#snippet children(field)}
							{@render selectControl(
								'theme-mode',
								'Theme mode',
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
								<Field.Field>
									<Field.Label for="palette" class="text-xs font-medium text-foreground/90">
										Palette
									</Field.Label>
									<Select.Root
										type="single"
										name={field.props.name}
										items={ADAPTIVE_PALETTE_OPTIONS}
										value={field.input}
										onValueChange={(next) => {
											if (next) field.onInput(next as Palette);
										}}
									>
										<Select.Trigger
											{...stripSelectHandlers(field.props)}
											id="palette"
											class="h-9 w-full"
										>
											<span class="flex min-w-0 items-center gap-2.5">
												<PaletteSwatches colors={selectedPaletteColors} />
												<span class="truncate">{selectedPaletteLabel}</span>
											</span>
										</Select.Trigger>
										<Select.Content>
											<Select.Group>
												{#each ADAPTIVE_PALETTE_OPTIONS as option (option.value)}
													<Select.Item value={option.value} label={option.label}>
														<span class="flex items-center gap-2.5">
															<PaletteSwatches
																colors={FIXED_PALETTE_VISUALS[
																	previewTheme === 'dark'
																		? ADAPTIVE_PALETTE_VISUALS[option.value as Palette].dark
																		: ADAPTIVE_PALETTE_VISUALS[option.value as Palette].light
																].colors}
															/>
															<span>{option.label}</span>
														</span>
													</Select.Item>
												{/each}
											</Select.Group>
										</Select.Content>
									</Select.Root>
								</Field.Field>
							{/snippet}
						</FormField>
					{:else}
						<FormField of={settingsForm} path={['fixedTheme']}>
							{#snippet children(field)}
								<Field.Field>
									<Field.Label for="palette" class="text-xs font-medium text-foreground/90">
										Palette
									</Field.Label>
									<Select.Root
										type="single"
										name={field.props.name}
										items={FIXED_PALETTE_OPTIONS}
										value={field.input}
										onValueChange={(next) => {
											if (next) field.onInput(next as FixedTheme);
										}}
									>
										<Select.Trigger
											{...stripSelectHandlers(field.props)}
											id="palette"
											class="h-9 w-full"
										>
											<span class="flex min-w-0 items-center gap-2.5">
												<PaletteSwatches colors={selectedPaletteColors} />
												<span class="truncate">{selectedPaletteLabel}</span>
											</span>
										</Select.Trigger>
										<Select.Content>
											<Select.Group>
												{#each FIXED_PALETTE_OPTIONS as option (option.value)}
													<Select.Item value={option.value} label={option.label}>
														<span class="flex items-center gap-2.5">
															<PaletteSwatches
																colors={FIXED_PALETTE_VISUALS[option.value as FixedTheme].colors}
															/>
															<span>{option.label}</span>
														</span>
													</Select.Item>
												{/each}
											</Select.Group>
										</Select.Content>
									</Select.Root>
								</Field.Field>
							{/snippet}
						</FormField>
					{/if}

					{#if values.graphType === 'heatmap'}
						<FormField of={settingsForm} path={['labels']}>
							{#snippet children(field)}
								{@render checkboxControl(
									'labels',
									'Show month labels and legend',
									field.props,
									field.input,
									(checked) => field.onInput(checked)
								)}
							{/snippet}
						</FormField>
					{/if}
				</Field.Group>

				<!-- Collapsible Advanced section -->
				<div class="border-t border-border pt-4">
					<button
						type="button"
						onclick={() => (advancedOpen = !advancedOpen)}
						aria-expanded={advancedOpen}
						aria-controls="advanced-settings"
						class="flex w-full items-center justify-between gap-2 rounded-md py-1 text-left text-xs font-medium text-muted-foreground transition-colors outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40"
					>
						<span class="inline-flex items-center gap-2">
							<IconAdjustmentsHorizontal class="size-3.5" aria-hidden="true" />
							<span>Advanced options</span>
							{#if advancedErrorCount > 0}
								<span
									class="rounded-full bg-destructive/12 px-1.5 py-0.5 text-[11px] font-medium text-destructive tabular-nums"
								>
									{advancedErrorCount}
									{advancedErrorCount === 1 ? 'error' : 'errors'}
								</span>
							{/if}
						</span>
						<IconChevronDown
							class={advancedOpen
								? 'size-4 rotate-180 transition-transform duration-150'
								: 'size-4 transition-transform duration-150'}
							aria-hidden="true"
						/>
					</button>

					{#if advancedOpen}
						<div id="advanced-settings" class="mt-4 flex flex-col gap-5">
							<Field.Group class="grid gap-3.5 sm:grid-cols-2">
								<FormField of={settingsForm} path={['timezone']}>
									{#snippet children(field)}
										{@render inputControl(
											'timezone',
											'Timezone',
											field.props,
											values.useAutoTimezone ? localTimezone : field.input,
											field.errors,
											{
												readonly: values.useAutoTimezone,
												class: 'sm:col-span-2',
												inputClass: 'h-9 font-mono text-xs max-sm:text-base'
											}
										)}
									{/snippet}
								</FormField>

								<FormField of={settingsForm} path={['useAutoTimezone']}>
									{#snippet children(field)}
										{@render checkboxControl(
											'auto-timezone',
											'Use browser timezone',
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
										{@render inputControl(
											'cell-size',
											'Cell size (px)',
											field.props,
											field.input,
											field.errors,
											{
												type: 'number',
												min: 1,
												max: 50,
												inputClass: 'h-9 tabular-nums max-sm:text-base'
											}
										)}
									{/snippet}
								</FormField>

								{#if values.graphType === 'heatmap'}
									<FormField of={settingsForm} path={['padding']}>
										{#snippet children(field)}
											{@render inputControl(
												'cell-gap',
												'Cell gap (px)',
												field.props,
												field.input,
												field.errors,
												{
													type: 'number',
													min: 0,
													max: 20,
													inputClass: 'h-9 tabular-nums max-sm:text-base'
												}
											)}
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
												{
													type: 'number',
													min: 0,
													max: 100,
													inputClass: 'h-9 tabular-nums max-sm:text-base'
												}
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
								{:else}
									<FormField of={settingsForm} path={['dotSize']}>
										{#snippet children(field)}
											{@render inputControl(
												'dot-size',
												'Dot size (px)',
												field.props,
												field.input,
												field.errors,
												{
													type: 'number',
													min: 1,
													max: 40,
													inputClass: 'h-9 tabular-nums max-sm:text-base'
												}
											)}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['speed']}>
										{#snippet children(field)}
											{@render inputControl(
												'speed',
												'Step speed (ms)',
												field.props,
												field.input,
												field.errors,
												{
													type: 'number',
													min: 20,
													max: 1000,
													step: 10,
													inputClass: 'h-9 tabular-nums max-sm:text-base'
												}
											)}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['snakeColor']}>
										{#snippet children(field)}
											<Field.Field data-invalid={field.errors ? true : undefined}>
												<Field.Label
													for="snake-color"
													class="text-xs font-medium text-foreground/90"
												>
													Snake color
												</Field.Label>
												<div class="flex items-center gap-2">
													<Input
														{...field.props}
														id="snake-color"
														type="color"
														value={field.input}
														class="h-9 w-12 shrink-0 cursor-pointer p-1"
														aria-invalid={!!field.errors}
													/>
													<span class="font-mono text-xs text-muted-foreground tabular-nums">
														{field.input}
													</span>
												</div>
												{#if field.errors}
													<Field.Error id="snake-color-error">{field.errors[0]}</Field.Error>
												{/if}
											</Field.Field>
										{/snippet}
									</FormField>
								{/if}
							</Field.Group>

							<Field.Set class="border-t border-border pt-4">
								<Field.Legend variant="label" class="text-xs font-medium text-foreground/90">
									Intensity thresholds (%)
								</Field.Legend>
								<Field.Description class="text-xs">
									Cutoff percentages from least to most active (Low &lt; Mid &lt; High).
								</Field.Description>
								<Field.Group class="grid grid-cols-3 gap-2.5">
									<FormField of={settingsForm} path={['ranges', 'low']}>
										{#snippet children(field)}
											{@render inputControl(
												'range-low',
												'Low',
												field.props,
												field.input,
												field.errors,
												{
													type: 'number',
													min: 1,
													max: 98,
													inputClass: 'h-9 tabular-nums max-sm:text-base'
												}
											)}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['ranges', 'mid']}>
										{#snippet children(field)}
											{@render inputControl(
												'range-mid',
												'Mid',
												field.props,
												field.input,
												field.errors,
												{
													type: 'number',
													min: 2,
													max: 99,
													inputClass: 'h-9 tabular-nums max-sm:text-base'
												}
											)}
										{/snippet}
									</FormField>

									<FormField of={settingsForm} path={['ranges', 'high']}>
										{#snippet children(field)}
											{@render inputControl(
												'range-high',
												'High',
												field.props,
												field.input,
												field.errors,
												{
													type: 'number',
													min: 3,
													max: 100,
													inputClass: 'h-9 tabular-nums max-sm:text-base'
												}
											)}
										{/snippet}
									</FormField>
								</Field.Group>
							</Field.Set>
						</div>
					{/if}
				</div>

				<div class="flex items-center gap-2 border-t border-border pt-4">
					<Button
						type="button"
						variant="ghost"
						size="sm"
						onclick={resetSettings}
						disabled={isDefault}
						class="text-muted-foreground hover:text-foreground"
					>
						<IconRotateClockwise data-icon="inline-start" />
						Reset
					</Button>
					<Button
						type="submit"
						variant="outline"
						size="sm"
						disabled={!validSettings?.id.trim()}
						class="ml-auto"
					>
						<IconRefresh data-icon="inline-start" />
						Refresh
					</Button>
				</div>
			</Field.Group>
		</Form>
	</aside>

	<!-- Right sticky preview + embed canvas -->
	<section class="flex min-w-0 flex-1 flex-col gap-6 lg:sticky lg:top-20" aria-busy={isUpdating}>
		<div class="flex flex-col gap-3">
			<div class="flex flex-wrap items-center justify-between gap-3">
				<div class="flex min-w-0 items-center gap-2.5">
					<h2 class="text-sm font-semibold tracking-tight">Preview</h2>
					<span class="text-xs text-muted-foreground">
						{#if previewStatus === 'invalid'}
							Paused — fix settings
						{:else if previewStatus === 'debouncing' || previewStatus === 'loading'}
							Updating…
						{:else if previewStatus === 'error'}
							Load failed
						{:else if values.themeMode === 'fixed'}
							{selectedPaletteLabel}
						{:else}
							{selectedPaletteLabel} · {previewTheme}
						{/if}
					</span>
				</div>

				<ToggleGroup.Root
					type="single"
					variant="outline"
					size="sm"
					value={previewTheme}
					onValueChange={(value) => {
						if (value === 'light' || value === 'dark') switchPreviewTheme(value);
					}}
					aria-label="Preview backdrop theme"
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
			</div>

			<ActivityPreview
				status={previewStatus}
				graphType={activeGraphType}
				paletteVisual={activePaletteVisual}
				imageUrl={preview.status === 'ready' ? preview.url : preview.lastUrl}
				imageRevision={preview.lastRevision}
				pendingImageUrl={preview.status === 'loading' && validSettings ? preview.url : ''}
				pendingRevision={preview.status === 'loading' ? preview.revision : 0}
				onPendingLoad={imageLoaded}
				onPendingError={imageFailed}
				alt={activeGraphType === 'snake'
					? 'Animated coding activity snake preview'
					: 'Coding activity heatmap preview'}
				href={isReady && activeGraphType === 'heatmap' ? viewerUrl : undefined}
				linkTitle="Open detailed activity stats"
				loadingText={previewStatus === 'debouncing' ? 'Updating…' : 'Rendering…'}
				errorTitle={previewStatus === 'invalid'
					? validSettings && !validSettings.id.trim()
						? 'Enter a Hackatime ID to preview'
						: `Fix ${formErrors.length} ${formErrors.length === 1 ? 'setting' : 'settings'} to preview`
					: 'Preview unavailable'}
				errorDescription={previewStatus === 'invalid'
					? 'Enter a valid Hackatime ID or fix the highlighted fields on the left.'
					: 'Check that the Hackatime ID exists and has public stats enabled, then try again.'}
				onRetry={previewStatus === 'error' ? retryPreview : undefined}
			>
				{#if previewStatus === 'invalid' && formErrors.length}
					<ValidationErrorList errors={formErrors} onFocus={focusField} />
				{/if}
			</ActivityPreview>

			<div class="flex flex-wrap items-center gap-2">
				{#if isReady}
					<Button href={viewerUrl} size="sm">
						<IconChartBar data-icon="inline-start" />
						View stats
					</Button>
				{:else}
					<Button disabled size="sm">
						<IconChartBar data-icon="inline-start" />
						View stats
					</Button>
				{/if}
				<CopyButton
					text={absoluteViewerUrl}
					label="Copy share link"
					copiedLabel="Link copied"
					failedLabel="Copy failed"
					size="sm"
					disabled={!isReady}
				/>
				{#if currentPreviewUrl && isReady}
					<Button
						href={currentPreviewUrl}
						target="_blank"
						rel="noopener noreferrer"
						variant="ghost"
						size="sm"
						class="text-muted-foreground hover:text-foreground"
					>
						<IconExternalLink data-icon="inline-start" />
						Open image
					</Button>
				{/if}
			</div>
		</div>

		<div class="flex flex-col gap-2.5 border-t border-border pt-6">
			<div>
				<h2 class="text-sm font-semibold tracking-tight">Embed snippet</h2>
				<p class="mt-0.5 text-xs text-muted-foreground">
					{#if previewStatus === 'invalid'}
						Fix invalid settings to generate your embed snippet.
					{:else if previewStatus === 'error'}
						Verify your Hackatime ID to generate a working embed snippet.
					{:else if values.themeMode === 'adaptive' && activeSnippetTab === 'html'}
						Automatically switches between light and dark themes in GitHub READMEs.
					{:else if activeSnippetTab === 'markdown'}
						Ready to paste into Markdown documents.
					{:else}
						Direct image URL for custom embeds.
					{/if}
				</p>
			</div>

			{#if previewStatus === 'invalid'}
				<div
					class="rounded-lg border border-dashed border-border bg-surface-subtle/50 p-4 text-xs text-muted-foreground"
				>
					Fix the highlighted settings errors to generate embed code.
				</div>
			{:else if previewStatus === 'error'}
				<div
					class="rounded-lg border border-dashed border-border bg-surface-subtle/50 p-4 text-xs text-muted-foreground"
				>
					Retry the preview above once the Hackatime ID resolves.
				</div>
			{:else if snippetTabs.length}
				<CodeSnippet tabs={snippetTabs} bind:activeTab={activeSnippetTab} />
			{/if}
		</div>
	</section>
</main>
