<script lang="ts">
	import { goto } from "$app/navigation";
	import { page } from "$app/state";
	import { mode, toggleMode } from "mode-watcher";
	import {
		createForm,
		Field as FormField,
		Form,
		getInput,
		isValid,
		reset,
		setInput,
		type FieldElementProps,
		type SubmitHandler,
	} from "@formisch/svelte";
	import type { HTMLInputTypeAttribute } from "svelte/elements";
	import * as v from "valibot";

	import CodeSnippet from "#lib/CodeSnippet.svelte";
	import * as Empty from "#lib/components/ui/empty/index.js";
	import * as Field from "#lib/components/ui/field/index.js";
	import * as Select from "#lib/components/ui/select/index.js";
	import * as ToggleGroup from "#lib/components/ui/toggle-group/index.js";
	import { Checkbox } from "#lib/components/ui/checkbox/index.js";
	import { Button } from "#lib/components/ui/button/index.js";
	import {
		Card,
		CardContent,
		CardDescription,
		CardHeader,
		CardTitle,
	} from "#lib/components/ui/card/index.js";
	import { Input } from "#lib/components/ui/input/index.js";
	import { Separator } from "#lib/components/ui/separator/index.js";
	import { Skeleton } from "#lib/components/ui/skeleton/index.js";
	import IconMoon from "@tabler/icons-svelte/icons/moon";
	import IconSun from "@tabler/icons-svelte/icons/sun";
	import {
		FIXED_THEMES,
		HeatmapSettingsSchema,
		RangesObjectSchema,
		SNAKE_DEFAULT_CELL_SIZE,
		type FixedTheme,
		type GraphType,
		type HeatmapSettingsInput,
		type HeatmapSettingsOutput,
		type Palette,
		type ThemeMode,
		type YearMode,
	} from "#lib/schemas/heatmap-settings.js";

	type PageTheme = "light" | "dark";
	type PreviewState = "idle" | "loading" | "ready" | "error";
	type SelectOption = { value: string; label: string };
	type InputOptions = {
		type?: HTMLInputTypeAttribute;
		min?: number;
		max?: number;
		step?: number;
		placeholder?: string;
		readonly?: boolean;
		autocomplete?: "off";
		spellcheck?: boolean;
		class?: string;
	};
	type PreviewRequest = {
		url: string;
		standaloneUrl: string;
		graphType: GraphType;
		revision: number;
	};
	type ResettableField =
		| "customYear"
		| "timezone"
		| "padding"
		| "rounding"
		| "dotSize"
		| "speed"
		| "snakeColor";

	const yearOptions: SelectOption[] = [
		{ value: "recent", label: "Last 365 days" },
		{ value: "current", label: "This calendar year" },
		{ value: "custom", label: "Choose a year" },
	];
	const themeOptions: SelectOption[] = [
		{ value: "adaptive", label: "Follow viewer theme" },
		{ value: "fixed", label: "Use one theme" },
	];
	const adaptivePaletteOptions: SelectOption[] = [
		{ value: "github", label: "GitHub" },
		{ value: "catppuccin", label: "Catppuccin" },
	];
	const fixedPaletteOptions: SelectOption[] = [
		{ value: "dark", label: "GitHub dark" },
		{ value: "light", label: "GitHub light" },
		{ value: "catppuccin_dark", label: "Catppuccin Mocha" },
		{ value: "catppuccin_light", label: "Catppuccin Latte" },
	];

	const previewFrameClass =
		"flex min-h-48 items-center justify-center rounded-md border border-border bg-background p-4 sm:min-h-64";

	const apiOrigin = import.meta.env.PROD
		? "https://hackatime-heatmap-preview.sanooj.uk"
		: "http://localhost:8282";

	const localTimezone = Intl.DateTimeFormat().resolvedOptions().timeZone;
	const schemaDefaults = {
		...v.getDefaults(HeatmapSettingsSchema),
		ranges: v.getDefaults(RangesObjectSchema),
	};
	const defaultOutput = v.parse(HeatmapSettingsSchema, schemaDefaults);

	const defaultCellSize = (type: GraphType) =>
		type === "snake" ? SNAKE_DEFAULT_CELL_SIZE : defaultOutput.cellSize;

	const paramOrDefault = (value: string | null, fallback: string) =>
		value?.trim() || fallback;

	const isFixedTheme = (value: string | null): value is FixedTheme =>
		FIXED_THEMES.includes(value as FixedTheme);

	const formatRanges = (ranges: HeatmapSettingsOutput["ranges"]) =>
		`${ranges.high},${ranges.mid},${ranges.low}`;

	const matchesDefaults = (
		current: unknown,
		defaults: Record<string, unknown>,
	): boolean =>
		typeof current === "object" &&
		current !== null &&
		Object.entries(defaults).every(([key, value]) => {
			const next = (current as Record<string, unknown>)[key];
			return value && typeof value === "object"
				? matchesDefaults(next, value as Record<string, unknown>)
				: next === value;
		});

	const initialParams = page.url.searchParams;
	const themeParam = initialParams.get("theme");
	const initialGraphType: GraphType =
		initialParams.get("type") === "snake" ||
		page.url.pathname.endsWith("/snake")
			? "snake"
			: schemaDefaults.graphType;
	const initialFixedTheme = isFixedTheme(themeParam) ? themeParam : undefined;
	const initialYear = initialParams.get("year")?.trim() ?? "";
	const initialYearMode: YearMode =
		initialYear === "current"
			? "current"
			: initialYear
				? "custom"
				: schemaDefaults.yearMode;

	const rawRanges = initialParams.get("ranges")?.trim();
	const rangeParts = rawRanges
		? rawRanges.split(",").map((part) => part.trim())
		: null;
	const initialRanges = rangeParts
		? {
				high: rangeParts[0] ?? "",
				mid: rangeParts[1] ?? "",
				low: rangeParts[2] ?? "",
			}
		: schemaDefaults.ranges;

	const initialInput: HeatmapSettingsInput = {
		...schemaDefaults,
		graphType: initialGraphType,
		id: paramOrDefault(initialParams.get("id"), schemaDefaults.id),
		yearMode: initialYearMode,
		customYear:
			initialYearMode === "custom"
				? initialYear
				: schemaDefaults.customYear,
		themeMode: initialFixedTheme ? "fixed" : schemaDefaults.themeMode,
		palette: themeParam?.startsWith("catppuccin")
			? "catppuccin"
			: schemaDefaults.palette,
		fixedTheme: initialFixedTheme ?? schemaDefaults.fixedTheme,
		timezone: paramOrDefault(
			initialParams.get("timezone"),
			schemaDefaults.timezone,
		),
		cellSize: paramOrDefault(
			initialParams.get("cell_size"),
			defaultCellSize(initialGraphType).toString(),
		),
		padding: paramOrDefault(
			initialParams.get("padding"),
			schemaDefaults.padding,
		),
		rounding: paramOrDefault(
			initialParams.get("rounding"),
			schemaDefaults.rounding,
		),
		labels: initialParams.get("labels") === "true",
		ranges: initialRanges,
		dotSize: paramOrDefault(
			initialParams.get("dot_size"),
			schemaDefaults.dotSize,
		),
		speed: paramOrDefault(initialParams.get("speed"), schemaDefaults.speed),
		snakeColor: paramOrDefault(
			initialParams.get("snake_color"),
			schemaDefaults.snakeColor,
		),
	};

	const settingsForm = createForm({
		schema: HeatmapSettingsSchema,
		initialInput,
		validate: "initial",
		revalidate: "input",
	});

	let pageTheme = $derived<PageTheme>(
		mode.current === "dark" ? "dark" : "light",
	);
	let values = $derived(getInput(settingsForm));
	let isDefault = $derived(matchesDefaults(values, schemaDefaults));
	let validSettings = $derived.by(() => {
		const result = v.safeParse(HeatmapSettingsSchema, values);
		return result.success ? result.output : null;
	});

	let previewUrl = $state("");
	let previewStandaloneUrl = $state("");
	let previewGraphType = $state<GraphType>(initialGraphType);
	let previewState = $state<PreviewState>("idle");
	let previewRevision = $state(0);
	let pendingPreview = $state<PreviewRequest | null>(null);
	let lastValidEmbedCode = $state("");

	function resolveTheme(
		settings: HeatmapSettingsOutput,
		systemTheme: PageTheme,
	): FixedTheme {
		if (settings.themeMode === "fixed") return settings.fixedTheme;
		if (settings.palette === "catppuccin") {
			return systemTheme === "dark"
				? "catppuccin_dark"
				: "catppuccin_light";
		}
		return systemTheme;
	}

	function buildSettingParams(
		settings: HeatmapSettingsOutput,
	): URLSearchParams {
		const params = new URLSearchParams();
		const timezone = settings.useAutoTimezone
			? localTimezone
			: settings.timezone;

		if (timezone !== defaultOutput.timezone)
			params.set("timezone", timezone);
		if (settings.yearMode === "current") params.set("year", "current");
		else if (settings.yearMode === "custom")
			params.set("year", settings.customYear.toString());

		if (settings.graphType === "snake") {
			if (settings.cellSize !== defaultCellSize("snake")) {
				params.set("cell_size", settings.cellSize.toString());
			}
			if (settings.dotSize !== defaultOutput.dotSize) {
				params.set("dot_size", settings.dotSize.toString());
			}
			if (settings.speed !== defaultOutput.speed) {
				params.set("speed", settings.speed.toString());
			}
			if (settings.snakeColor !== defaultOutput.snakeColor) {
				params.set("snake_color", settings.snakeColor);
			}
		} else {
			if (settings.cellSize !== defaultOutput.cellSize) {
				params.set("cell_size", settings.cellSize.toString());
			}
			if (settings.padding !== defaultOutput.padding) {
				params.set("padding", settings.padding.toString());
			}
			if (settings.rounding !== defaultOutput.rounding) {
				params.set("rounding", settings.rounding.toString());
			}
			if (settings.labels) params.set("labels", "true");
		}

		const rangesParam = formatRanges(settings.ranges);
		if (rangesParam !== formatRanges(defaultOutput.ranges))
			params.set("ranges", rangesParam);
		return params;
	}

	function buildApiUrl(
		settings: HeatmapSettingsOutput,
		themeOverride: FixedTheme,
		standalone = false,
	): string {
		const params = buildSettingParams(settings);
		params.set("id", settings.id);
		params.set("theme", themeOverride);
		if (standalone) params.set("standalone", "true");

		const endpoint =
			settings.graphType === "snake" ? `${apiOrigin}/snake` : apiOrigin;
		return `${endpoint}?${params.toString()}`;
	}

	function buildShareSearch(settings: HeatmapSettingsOutput): string {
		const params = new URLSearchParams();
		if (settings.graphType !== defaultOutput.graphType)
			params.set("type", settings.graphType);
		if (settings.id !== defaultOutput.id) params.set("id", settings.id);
		if (settings.themeMode === "fixed")
			params.set("theme", settings.fixedTheme);
		else if (settings.palette !== defaultOutput.palette)
			params.set("theme", settings.palette);

		for (const [key, value] of buildSettingParams(settings)) {
			params.set(key, value);
		}
		const query = params.toString();
		return query ? `?${query}` : "";
	}

	function buildEmbedCode(settings: HeatmapSettingsOutput): string {
		const alt =
			settings.graphType === "snake"
				? "Hackatime snake animation"
				: "Hackatime activity heatmap";
		const image = (src: string) => `<img alt="${alt}" src="${src}">`;

		if (settings.themeMode === "adaptive") {
			const lightUrl = buildApiUrl(
				settings,
				resolveTheme(settings, "light"),
			);
			const darkUrl = buildApiUrl(
				settings,
				resolveTheme(settings, "dark"),
			);
			const picture = `<picture>\n  <source media="(prefers-color-scheme: dark)" srcset="${darkUrl}">\n  ${image(lightUrl)}\n</picture>`;

			if (settings.graphType === "snake") return picture;
			return `<a href="${buildApiUrl(settings, resolveTheme(settings, "light"), true)}" title="View daily activity details">\n  ${picture}\n</a>`;
		}

		const imageUrl = buildApiUrl(settings, settings.fixedTheme);
		if (settings.graphType === "snake") return image(imageUrl);
		return `<a href="${buildApiUrl(settings, settings.fixedTheme, true)}" title="View daily activity details">\n  ${image(imageUrl)}\n</a>`;
	}

	let currentPreviewUrl = $derived(
		validSettings
			? buildApiUrl(validSettings, resolveTheme(validSettings, pageTheme))
			: "",
	);
	let standaloneUrl = $derived(
		validSettings
			? buildApiUrl(
					validSettings,
					resolveTheme(validSettings, pageTheme),
					true,
				)
			: "",
	);
	let shareSearch = $derived(
		validSettings ? buildShareSearch(validSettings) : "",
	);
	let currentEmbedCode = $derived(
		validSettings ? buildEmbedCode(validSettings) : "",
	);
	let embedCode = $derived(currentEmbedCode || lastValidEmbedCode);

	$effect(() => {
		if (currentEmbedCode) lastValidEmbedCode = currentEmbedCode;
	});

	$effect(() => {
		if (!validSettings) {
			pendingPreview = null;
			previewState = "idle";
			return;
		}

		const url = currentPreviewUrl;
		const standalone = standaloneUrl;
		const type = validSettings.graphType;
		const nextSearch = shareSearch;
		const timeout = window.setTimeout(() => {
			requestPreview(url, standalone, type);

			const currentUrl = page.shallow?.url ?? page.url;
			if (currentUrl.search !== nextSearch) {
				const nextUrl = new URL(currentUrl.href);
				nextUrl.search = nextSearch;
				void goto(nextUrl, { shallow: true, replace: true });
			}
		}, 300);

		return () => window.clearTimeout(timeout);
	});

	function ensureValidField(path: ResettableField, fallback: string) {
		if (!isValid(settingsForm, { path: [path] })) {
			setInput(settingsForm, { path: [path], input: fallback });
		}
	}

	function setGraphType(nextType: GraphType) {
		if (nextType === values.graphType) return;

		if (nextType === "snake") {
			ensureValidField("padding", schemaDefaults.padding);
			ensureValidField("rounding", schemaDefaults.rounding);
		} else {
			ensureValidField("dotSize", schemaDefaults.dotSize);
			ensureValidField("speed", schemaDefaults.speed);
			ensureValidField("snakeColor", schemaDefaults.snakeColor);
		}

		setInput(settingsForm, { path: ["graphType"], input: nextType });
		setInput(settingsForm, {
			path: ["cellSize"],
			input: defaultCellSize(nextType).toString(),
		});
	}

	function resetSettings() {
		reset(settingsForm, { initialInput: schemaDefaults });
	}

	const handleSubmit: SubmitHandler<typeof HeatmapSettingsSchema> = (
		output,
	) => {
		const theme = resolveTheme(output, pageTheme);
		requestPreview(
			buildApiUrl(output, theme),
			buildApiUrl(output, theme, true),
			output.graphType,
			true,
		);
	};

	function requestPreview(
		url: string,
		standalone: string,
		type: GraphType,
		force = false,
	) {
		if (url === previewUrl && !force) {
			pendingPreview = null;
			previewState = "ready";
			return;
		}

		if (pendingPreview?.url === url && !force) return;
		previewRevision += 1;
		pendingPreview = {
			url,
			standaloneUrl: standalone,
			graphType: type,
			revision: previewRevision,
		};
		previewState = "loading";
	}

	function imageLoaded(url: string) {
		if (pendingPreview?.url !== url) return;
		previewUrl = url;
		previewStandaloneUrl = pendingPreview.standaloneUrl;
		previewGraphType = pendingPreview.graphType;
		pendingPreview = null;
		previewState = "ready";
	}

	function imageFailed(url: string) {
		if (pendingPreview?.url !== url) return;
		pendingPreview = null;
		previewState = "error";
	}
</script>

{#snippet inputControl(
	id: string,
	label: string,
	props: FieldElementProps,
	value: string | undefined,
	errors: [string, ...string[]] | null,
	options?: InputOptions,
)}
	<Field.Field
		class={options?.class}
		data-invalid={errors ? true : undefined}
	>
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
	onValueChange: (value: string) => void,
)}
	{const { name, oninput, onchange, ...triggerProps } = $derived(props)}
	<Field.Field>
		<Field.Label for={id}>{label}</Field.Label>
		<Select.Root
			type="single"
			{name}
			items={options}
			{value}
			onValueChange={(next) => {
				if (next) onValueChange(next);
			}}
		>
			<Select.Trigger {...triggerProps} {id} class="w-full">
				<Select.Value {placeholder} />
			</Select.Trigger>
			<Select.Content>
				<Select.Group>
					{#each options as option (option.value)}
						<Select.Item value={option.value} label={option.label}>
							{option.label}
						</Select.Item>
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
	className?: string,
)}
	{const { oninput, onchange, ...checkboxProps } = $derived(props)}
	<Field.Field orientation="horizontal" class={className}>
		<Checkbox
			{...checkboxProps}
			{id}
			checked={checked ?? false}
			{onCheckedChange}
		/>
		<Field.Label for={id} class="font-normal">{label}</Field.Label>
	</Field.Field>
{/snippet}

{#snippet previewImage(alt: string)}
	<img src={previewUrl} {alt} class="max-h-120 max-w-full object-contain" />
{/snippet}

<svelte:head>
	<title>Hackatime Heatmap</title>
	<meta
		name="description"
		content="Create a Hackatime activity heatmap or snake animation."
	/>
</svelte:head>

<div class="min-h-screen bg-background text-foreground">
	<header
		class="mx-auto flex max-w-6xl items-center justify-between gap-4 px-4 py-4 sm:px-6"
	>
		<a
			href="/"
			class="text-sm font-semibold"
			aria-label="Hackatime Heatmap home"
		>
			Hackatime Heatmap
		</a>
		<nav
			class="flex items-center gap-2 sm:gap-4"
			aria-label="Main navigation"
		>
			<a
				href={`${apiOrigin}/docs`}
				class="text-sm text-muted-foreground hover:text-foreground"
			>
				API docs
			</a>
			<a
				href="https://github.com/ImShyMike/hackatime-heatmap"
				target="_blank"
				rel="noopener noreferrer"
				class="hidden text-sm text-muted-foreground hover:text-foreground sm:inline"
			>
				GitHub
			</a>
			<Button
				variant="outline"
				size="icon"
				onclick={toggleMode}
				aria-label="Toggle theme"
			>
				{#if pageTheme === "dark"}
					<IconSun data-icon="inline-start" />
				{:else}
					<IconMoon data-icon="inline-start" />
				{/if}
			</Button>
		</nav>
	</header>
	<Separator />

	<main
		class="mx-auto grid max-w-6xl gap-6 px-4 py-6 sm:px-6 lg:grid-cols-12"
	>
		<h1 class="sr-only">Hackatime Heatmap</h1>
		<Card class="lg:col-span-5">
			<CardHeader>
				<CardTitle>Settings</CardTitle>
			</CardHeader>
			<CardContent>
				<Form of={settingsForm} onsubmit={handleSubmit}>
					<Field.Group class="gap-5">
						<FormField of={settingsForm} path={["graphType"]}>
							{#snippet children(field)}
								<Field.Set>
									<Field.Legend variant="label">
										Format
									</Field.Legend>
									<ToggleGroup.Root
										type="single"
										variant="outline"
										value={field.input}
										onValueChange={(value) => {
											if (
												value === "heatmap" ||
												value === "snake"
											)
												setGraphType(value);
										}}
										class="w-full"
										aria-label="Format"
									>
										<ToggleGroup.Item
											value="heatmap"
											class="flex-1"
										>
											Heatmap
										</ToggleGroup.Item>
										<ToggleGroup.Item
											value="snake"
											class="flex-1"
										>
											Snake
										</ToggleGroup.Item>
									</ToggleGroup.Root>
								</Field.Set>
							{/snippet}
						</FormField>

						<FormField of={settingsForm} path={["id"]}>
							{#snippet children(field)}
								{@render inputControl(
									"user-id",
									"Hackatime ID",
									field.props,
									field.input,
									field.errors,
									{
										autocomplete: "off",
										spellcheck: false,
										placeholder: "Username or ID",
									},
								)}
							{/snippet}
						</FormField>

						<Field.Group class="grid gap-4 sm:grid-cols-2">
							<FormField of={settingsForm} path={["yearMode"]}>
								{#snippet children(field)}
									{@render selectControl(
										"year-mode",
										"Time window",
										yearOptions,
										"Choose a time window",
										field.props,
										field.input,
										(value) => {
											if (value !== "custom") {
												ensureValidField(
													"customYear",
													schemaDefaults.customYear,
												);
											}
											field.onInput(value as YearMode);
										},
									)}
								{/snippet}
							</FormField>

							{#if values.yearMode === "custom"}
								<FormField
									of={settingsForm}
									path={["customYear"]}
								>
									{#snippet children(field)}
										{@render inputControl(
											"custom-year",
											"Year",
											field.props,
											field.input,
											field.errors,
											{
												type: "number",
												min: 2010,
												max: 2100,
											},
										)}
									{/snippet}
								</FormField>
							{/if}
						</Field.Group>

						<Field.Group class="grid gap-4 sm:grid-cols-2">
							<FormField of={settingsForm} path={["themeMode"]}>
								{#snippet children(field)}
									{@render selectControl(
										"theme-mode",
										"Theme",
										themeOptions,
										"Choose theme behavior",
										field.props,
										field.input,
										(value) =>
											field.onInput(value as ThemeMode),
									)}
								{/snippet}
							</FormField>

							{#if values.themeMode === "adaptive"}
								<FormField of={settingsForm} path={["palette"]}>
									{#snippet children(field)}
										{@render selectControl(
											"palette",
											"Palette",
											adaptivePaletteOptions,
											"Choose a palette",
											field.props,
											field.input,
											(value) =>
												field.onInput(value as Palette),
										)}
									{/snippet}
								</FormField>
							{:else}
								<FormField
									of={settingsForm}
									path={["fixedTheme"]}
								>
									{#snippet children(field)}
										{@render selectControl(
											"palette",
											"Palette",
											fixedPaletteOptions,
											"Choose a palette",
											field.props,
											field.input,
											(value) =>
												field.onInput(
													value as FixedTheme,
												),
										)}
									{/snippet}
								</FormField>
							{/if}
						</Field.Group>

						<Separator />

						<Field.Set>
							<Field.Legend variant="label">Display</Field.Legend>
							<Field.Group class="grid gap-4 sm:grid-cols-2">
								<FormField
									of={settingsForm}
									path={["timezone"]}
								>
									{#snippet children(field)}
										{@render inputControl(
											"timezone",
											"Timezone",
											field.props,
											values.useAutoTimezone
												? localTimezone
												: field.input,
											field.errors,
											{
												readonly:
													values.useAutoTimezone,
												class: "sm:col-span-2",
											},
										)}
									{/snippet}
								</FormField>

								<FormField
									of={settingsForm}
									path={["useAutoTimezone"]}
								>
									{#snippet children(field)}
										{@render checkboxControl(
											"auto-timezone",
											"Use local timezone",
											field.props,
											field.input,
											(checked) => {
												if (checked)
													ensureValidField(
														"timezone",
														schemaDefaults.timezone,
													);
												field.onInput(checked);
											},
											"sm:col-span-2",
										)}
									{/snippet}
								</FormField>

								<FormField
									of={settingsForm}
									path={["cellSize"]}
								>
									{#snippet children(field)}
										{@render inputControl(
											"cell-size",
											"Cell size (px)",
											field.props,
											field.input,
											field.errors,
											{ type: "number", min: 1, max: 50 },
										)}
									{/snippet}
								</FormField>

								{#if values.graphType === "heatmap"}
									<FormField
										of={settingsForm}
										path={["padding"]}
									>
										{#snippet children(field)}
											{@render inputControl(
												"cell-gap",
												"Cell gap (px)",
												field.props,
												field.input,
												field.errors,
												{
													type: "number",
													min: 0,
													max: 20,
												},
											)}
										{/snippet}
									</FormField>

									<FormField
										of={settingsForm}
										path={["rounding"]}
									>
										{#snippet children(field)}
											{@render inputControl(
												"rounding",
												"Corner rounding (%)",
												field.props,
												field.input,
												field.errors,
												{
													type: "number",
													min: 0,
													max: 100,
												},
											)}
										{/snippet}
									</FormField>

									<FormField
										of={settingsForm}
										path={["labels"]}
									>
										{#snippet children(field)}
											{@render checkboxControl(
												"labels",
												"Show labels",
												field.props,
												field.input,
												(checked) =>
													field.onInput(checked),
											)}
										{/snippet}
									</FormField>
								{:else}
									<FormField
										of={settingsForm}
										path={["dotSize"]}
									>
										{#snippet children(field)}
											{@render inputControl(
												"dot-size",
												"Dot size (px)",
												field.props,
												field.input,
												field.errors,
												{
													type: "number",
													min: 1,
													max: 40,
												},
											)}
										{/snippet}
									</FormField>

									<FormField
										of={settingsForm}
										path={["speed"]}
									>
										{#snippet children(field)}
											{@render inputControl(
												"speed",
												"Step speed (ms)",
												field.props,
												field.input,
												field.errors,
												{
													type: "number",
													min: 20,
													max: 1000,
													step: 10,
												},
											)}
										{/snippet}
									</FormField>

									<FormField
										of={settingsForm}
										path={["snakeColor"]}
									>
										{#snippet children(field)}
											{@render inputControl(
												"snake-color",
												"Snake color",
												field.props,
												field.input,
												field.errors,
												{ type: "color" },
											)}
										{/snippet}
									</FormField>
								{/if}
							</Field.Group>
						</Field.Set>

						<Field.Set>
							<Field.Legend variant="label">
								Activity thresholds (%)
							</Field.Legend>
							<Field.Description>
								Set the percentage cutoff for each color level
								(Low &lt; Medium &lt; High).
							</Field.Description>
							<Field.Group class="grid grid-cols-3 gap-3">
								<FormField
									of={settingsForm}
									path={["ranges", "low"]}
								>
									{#snippet children(field)}
										{@render inputControl(
											"range-low",
											"Low",
											field.props,
											field.input,
											field.errors,
											{ type: "number", min: 1, max: 98 },
										)}
									{/snippet}
								</FormField>

								<FormField
									of={settingsForm}
									path={["ranges", "mid"]}
								>
									{#snippet children(field)}
										{@render inputControl(
											"range-mid",
											"Medium",
											field.props,
											field.input,
											field.errors,
											{ type: "number", min: 2, max: 99 },
										)}
									{/snippet}
								</FormField>

								<FormField
									of={settingsForm}
									path={["ranges", "high"]}
								>
									{#snippet children(field)}
										{@render inputControl(
											"range-high",
											"High",
											field.props,
											field.input,
											field.errors,
											{
												type: "number",
												min: 3,
												max: 100,
											},
										)}
									{/snippet}
								</FormField>
							</Field.Group>
						</Field.Set>

						<div class="flex gap-2">
							<Button
								type="button"
								variant="outline"
								onclick={resetSettings}
								disabled={isDefault}
							>
								Reset
							</Button>
							<Button
								type="submit"
								disabled={!validSettings}
								class="flex-1"
							>
								Refresh preview
							</Button>
						</div>
					</Field.Group>
				</Form>
			</CardContent>
		</Card>

		<div class="grid min-w-0 content-start gap-6 lg:col-span-7">
			<Card>
				<CardHeader class="flex-row items-start justify-between">
					<CardTitle>Preview</CardTitle>
					{#if previewState === "error" && previewUrl}
						<CardDescription
							class="text-destructive"
							aria-live="polite"
						>
							Could not update preview
						</CardDescription>
					{/if}
				</CardHeader>
				<CardContent class="grid gap-4">
					{#if pendingPreview}
						<div
							class={previewFrameClass}
							role="status"
							aria-label="Updating preview"
						>
							<Skeleton
								class="h-32 w-full sm:h-48"
								aria-hidden="true"
							/>
						</div>
					{:else if previewUrl}
						<div
							class="relative flex min-h-48 items-center justify-center sm:min-h-64"
						>
							{#if previewGraphType === "heatmap"}
								<a
									href={previewStandaloneUrl}
									target="_blank"
									rel="noopener noreferrer"
									class={previewFrameClass}
								>
									{@render previewImage(
										"Coding activity heatmap preview",
									)}
								</a>
							{:else}
								<div class={previewFrameClass}>
									{@render previewImage(
										"Animated coding activity snake preview",
									)}
								</div>
							{/if}
						</div>
					{:else}
						<Empty.Root>
							<Empty.Header>
								<Empty.Title>
									{previewState === "error"
										? "Preview unavailable"
										: "No preview yet"}
								</Empty.Title>
								<Empty.Description>
									{previewState === "error"
										? "Check the Hackatime ID and try again."
										: "Update the preview to see your activity."}
								</Empty.Description>
							</Empty.Header>
						</Empty.Root>
					{/if}
					{#if pendingPreview}
						{#key pendingPreview.revision}
							<img
								src={pendingPreview.url}
								alt=""
								aria-hidden="true"
								class="sr-only"
								onload={(event) =>
									imageLoaded(
										(
											event.currentTarget as HTMLImageElement
										).getAttribute("src") ?? "",
									)}
								onerror={(event) =>
									imageFailed(
										(
											event.currentTarget as HTMLImageElement
										).getAttribute("src") ?? "",
									)}
							/>
						{/key}
					{/if}
				</CardContent>
			</Card>

			<Card>
				<CardHeader>
					<CardTitle>Embed code</CardTitle>
					{#if !validSettings && embedCode}
						<CardDescription>
							Showing last valid embed code
						</CardDescription>
					{/if}
				</CardHeader>
				<CardContent>
					{#if embedCode}
						<CodeSnippet code={embedCode} class="w-full" />
					{:else}
						<p class="text-sm text-muted-foreground">
							Fix the settings errors to generate embed code.
						</p>
					{/if}
				</CardContent>
			</Card>
		</div>
	</main>
</div>
