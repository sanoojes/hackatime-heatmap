import * as v from 'valibot';

export const GRAPH_TYPES = ['heatmap', 'snake'] as const;
export const OUTPUT_FORMATS = ['svg', 'png'] as const;
export const YEAR_MODES = ['recent', 'current', 'custom'] as const;
export const THEME_MODES = ['adaptive', 'fixed'] as const;
export const PALETTES = ['github', 'catppuccin'] as const;
export const FIXED_THEMES = ['dark', 'light', 'catppuccin_dark', 'catppuccin_light'] as const;
export const ALL_THEMES = [...FIXED_THEMES, 'auto', 'catppuccin'] as const;
export const SNAKE_DEFAULT_CELL_SIZE = 14;
export const DEFAULT_TIMEZONE = 'UTC';
export const DEFAULT_RANGES = '70,30,10';
export const DEFAULT_SAMPLE_ID = '263';

export type GraphType = (typeof GRAPH_TYPES)[number];
export type OutputFormat = (typeof OUTPUT_FORMATS)[number];
export type YearMode = (typeof YEAR_MODES)[number];
export type ThemeMode = (typeof THEME_MODES)[number];
export type Palette = (typeof PALETTES)[number];
export type FixedTheme = (typeof FIXED_THEMES)[number];
export type AnyTheme = (typeof ALL_THEMES)[number];

export type ValidationErrorItem = {
	key: string;
	label: string;
	message: string;
	elementId?: string;
};

const idSchema = v.pipe(
	v.string(),
	v.trim(),
	v.minLength(1, 'Enter a Hackatime ID.'),
	v.maxLength(64, 'Hackatime IDs can be at most 64 characters.'),
	v.regex(/^[a-zA-Z0-9_.-]+$/, 'Use only letters, numbers, underscores, hyphens, and periods.'),
	v.notValues(['.', '..'], 'A period-only ID is not valid.')
);

const MAX_TIMEZONE_CACHE = 128;
const timezoneValidityCache = new Map<string, boolean>();

function isCanonicalIanaTimezone(timezone: string): boolean {
	const cached = timezoneValidityCache.get(timezone);
	if (cached !== undefined) return cached;

	let valid = false;
	try {
		const canonical = new Intl.DateTimeFormat('en-US', { timeZone: timezone }).resolvedOptions()
			.timeZone;
		valid = canonical === timezone;
	} catch {
		valid = false;
	}

	if (timezoneValidityCache.size >= MAX_TIMEZONE_CACHE) {
		const oldest = timezoneValidityCache.keys().next().value;
		if (oldest !== undefined) timezoneValidityCache.delete(oldest);
	}
	timezoneValidityCache.set(timezone, valid);
	return valid;
}

const timezoneSchema = v.pipe(
	v.string(),
	v.trim(),
	v.minLength(1, 'Enter a timezone.'),
	v.maxLength(64, 'Timezones can be at most 64 characters.'),
	v.check((timezone) => !/^[+-]/.test(timezone), 'Enter an IANA timezone, not a UTC offset.'),
	v.check(isCanonicalIanaTimezone, 'Enter a valid IANA timezone, such as Europe/London.')
);

const integerStringRange = (minimum: number, maximum: number, label: string) =>
	v.pipe(
		v.string(),
		v.trim(),
		v.nonEmpty(`Enter a ${label.toLowerCase()}.`),
		v.toNumber(`${label} must be a number.`),
		v.integer(`${label} must be a whole number.`),
		v.minValue(minimum, `${label} must be at least ${minimum}.`),
		v.maxValue(maximum, `${label} must be at most ${maximum}.`)
	);

export const RangesObjectSchema = v.object({
	low: v.optional(integerStringRange(1, 100, 'Low threshold'), '10'),
	mid: v.optional(integerStringRange(1, 100, 'Medium threshold'), '30'),
	high: v.optional(integerStringRange(1, 100, 'High threshold'), '70')
});

const rangesSchema = v.pipe(
	RangesObjectSchema,
	v.forward(
		v.partialCheck(
			[['mid'], ['low']],
			(input) => input.mid > input.low,
			'Medium must be greater than low.'
		),
		['mid']
	),
	v.forward(
		v.partialCheck(
			[['high'], ['mid']],
			(input) => input.high > input.mid,
			'High must be greater than medium.'
		),
		['high']
	)
);

const snakeColorSchema = v.pipe(
	v.string(),
	v.trim(),
	v.regex(/^#(?:[\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})$/i, 'Use a 3, 4, 6, or 8 digit hex color.')
);

export const HeatmapSettingsSchema = v.object({
	graphType: v.optional(v.picklist(GRAPH_TYPES), 'heatmap'),
	format: v.optional(v.picklist(OUTPUT_FORMATS), 'svg'),
	id: v.optional(v.union([v.literal(''), idSchema]), ''),
	yearMode: v.optional(v.picklist(YEAR_MODES), 'recent'),
	customYear: v.optional(integerStringRange(2010, 2100, 'Year'), () =>
		new Date().getFullYear().toString()
	),
	themeMode: v.optional(v.picklist(THEME_MODES), 'adaptive'),
	palette: v.optional(v.picklist(PALETTES), 'github'),
	fixedTheme: v.optional(v.picklist(FIXED_THEMES), 'dark'),
	useAutoTimezone: v.optional(v.boolean(), false),
	timezone: v.optional(timezoneSchema, DEFAULT_TIMEZONE),
	cellSize: v.optional(integerStringRange(1, 50, 'Cell size'), '10'),
	padding: v.optional(integerStringRange(0, 20, 'Cell gap'), '3'),
	rounding: v.optional(integerStringRange(0, 100, 'Corner rounding'), '20'),
	labels: v.optional(v.boolean(), false),
	ranges: rangesSchema,
	dotSize: v.optional(integerStringRange(1, 40, 'Dot size'), '10'),
	speed: v.optional(integerStringRange(20, 1000, 'Step speed'), '120'),
	snakeColor: v.optional(snakeColorSchema, '#7c3aed')
});

export type HeatmapSettingsInput = v.InferInput<typeof HeatmapSettingsSchema>;
export type HeatmapSettingsOutput = v.InferOutput<typeof HeatmapSettingsSchema>;

export const BUILDER_FIELD_META: Record<string, { id: string; label: string }> = {
	id: { id: 'user-id', label: 'Hackatime ID' },
	customYear: { id: 'custom-year', label: 'Year' },
	timezone: { id: 'timezone', label: 'Timezone' },
	cellSize: { id: 'cell-size', label: 'Cell size' },
	padding: { id: 'cell-gap', label: 'Cell gap' },
	rounding: { id: 'rounding', label: 'Corner rounding' },
	dotSize: { id: 'dot-size', label: 'Dot size' },
	speed: { id: 'speed', label: 'Step speed' },
	snakeColor: { id: 'snake-color', label: 'Snake color' },
	'ranges.low': { id: 'range-low', label: 'Low threshold' },
	'ranges.mid': { id: 'range-mid', label: 'Medium threshold' },
	'ranges.high': { id: 'range-high', label: 'High threshold' }
};

const VIEW_FIELD_META: Record<string, { label: string }> = {
	type: { label: 'Format' },
	id: { label: 'Hackatime ID' },
	year: { label: 'Year' },
	theme: { label: 'Theme' },
	timezone: { label: 'Timezone' },
	cell_size: { label: 'Cell size' },
	padding: { label: 'Cell gap' },
	rounding: { label: 'Corner rounding' },
	labels: { label: 'Show labels' },
	ranges: { label: 'Activity thresholds' },
	dot_size: { label: 'Dot size' },
	speed: { label: 'Step speed' },
	snake_color: { label: 'Snake color' }
};

const yearQuerySchema = v.pipe(
	v.string(),
	v.trim(),
	v.check((value) => {
		if (value.toLowerCase() === 'current') return true;
		if (!/^\d{4}$/.test(value)) return false;
		const year = Number(value);
		return year >= 2010 && year <= 2100;
	}, 'Use "current" or a whole year between 2010 and 2100.'),
	v.transform((value) => (value.toLowerCase() === 'current' ? 'current' : value))
);

const rangesQuerySchema = v.pipe(
	v.string(),
	v.trim(),
	v.check((value) => {
		const parts = value.split(',').map((part) => part.trim());
		if (parts.length !== 3) return false;
		return parts.every((part) => {
			if (!/^\d+$/.test(part)) return false;
			const num = Number(part);
			return Number.isInteger(num) && num >= 1 && num <= 100;
		});
	}, 'Use three comma-separated whole numbers from 1 to 100 (e.g. 70,30,10).'),
	v.check((value) => {
		const [high, mid, low] = value.split(',').map((part) => Number(part.trim()));
		return high > mid && mid > low;
	}, 'Thresholds must be descending (high > medium > low), e.g. 70,30,10.'),
	v.transform((value) =>
		value
			.split(',')
			.map((part) => Number(part.trim()))
			.join(',')
	)
);

const booleanQuerySchema = v.pipe(
	v.string(),
	v.trim(),
	v.picklist(['true', 'false'], 'Use "true" or "false".'),
	v.transform((value) => value === 'true')
);

const CommonViewQuerySchema = v.object({
	type: v.optional(v.picklist(GRAPH_TYPES, 'Format must be "heatmap" or "snake".'), 'heatmap'),
	format: v.optional(v.picklist(OUTPUT_FORMATS), 'svg'),
	id: idSchema,
	timezone: v.optional(timezoneSchema, DEFAULT_TIMEZONE),
	theme: v.optional(
		v.picklist(
			ALL_THEMES,
			'Use dark, light, catppuccin_dark, catppuccin_light, auto, or catppuccin.'
		),
		'dark'
	),
	ranges: v.optional(rangesQuerySchema, DEFAULT_RANGES),
	year: v.optional(yearQuerySchema),
	cell_size: v.optional(integerStringRange(1, 50, 'Cell size'))
});

const HeatmapViewQuerySchema = v.object({
	...CommonViewQuerySchema.entries,
	padding: v.optional(integerStringRange(0, 20, 'Cell gap')),
	rounding: v.optional(integerStringRange(0, 100, 'Corner rounding')),
	labels: v.optional(booleanQuerySchema)
});

const SnakeViewQuerySchema = v.object({
	...CommonViewQuerySchema.entries,
	dot_size: v.optional(integerStringRange(1, 40, 'Dot size')),
	speed: v.optional(integerStringRange(20, 1000, 'Step speed')),
	snake_color: v.optional(snakeColorSchema)
});

export type ValidatedViewParams = {
	graphType: GraphType;
	format: OutputFormat;
	id: string;
	timezone: string;
	theme: AnyTheme;
	ranges: string;
	year?: string;
	cell_size?: number;
	padding?: number;
	rounding?: number;
	labels?: boolean;
	dot_size?: number;
	speed?: number;
	snake_color?: string;
};

export type ViewParamsResult =
	| { kind: 'missing-id' }
	| { kind: 'invalid'; errors: ValidationErrorItem[] }
	| { kind: 'valid'; data: ValidatedViewParams };

export function extractValidationErrors(
	issues: v.BaseIssue<unknown>[],
	meta: Record<string, { id?: string; label: string }>
): ValidationErrorItem[] {
	const seen = new Set<string>();
	const items: ValidationErrorItem[] = [];
	for (const issue of issues) {
		const path = issue.path?.map((part) => String(part.key)).join('.') ?? '';
		if (seen.has(path)) continue;
		seen.add(path);
		const entry = meta[path];
		items.push({
			key: path || issue.message,
			label: entry?.label ?? 'Setting',
			elementId: entry?.id,
			message: issue.message
		});
	}
	return items;
}

export function parseViewParams(searchParams: Pick<URLSearchParams, 'get'>): ViewParamsResult {
	const rawId = searchParams.get('id');
	if (rawId === null || rawId.trim() === '') {
		return { kind: 'missing-id' };
	}

	const rawType = searchParams.get('type');
	const isSnake = rawType === 'snake';
	const schema = isSnake ? SnakeViewQuerySchema : HeatmapViewQuerySchema;
	const keys = isSnake
		? [
				'type',
				'id',
				'timezone',
				'theme',
				'ranges',
				'year',
				'cell_size',
				'dot_size',
				'speed',
				'snake_color'
			]
		: [
				'type',
				'id',
				'timezone',
				'theme',
				'ranges',
				'year',
				'cell_size',
				'format',
				'padding',
				'rounding',
				'labels'
			];

	const raw: Record<string, string> = {};
	for (const key of keys) {
		const value = searchParams.get(key);
		if (value !== null) raw[key] = value;
	}

	const result = v.safeParse(schema, raw);
	if (!result.success) {
		return {
			kind: 'invalid',
			errors: extractValidationErrors(result.issues, VIEW_FIELD_META)
		};
	}

	return {
		kind: 'valid',
		data: {
			...result.output,
			graphType: result.output.type
		}
	};
}

const finiteNonNegativeNumber = v.pipe(v.number(), v.finite(), v.minValue(0));

export const LanguageStatSchema = v.object({
	name: v.pipe(v.string(), v.minLength(1)),
	total_seconds: finiteNonNegativeNumber,
	percent: v.pipe(v.number(), v.finite(), v.minValue(0), v.maxValue(100))
});

export const PublicStatsResponseSchema = v.object({
	data: v.object({
		total_seconds: finiteNonNegativeNumber,
		daily_average: v.optional(finiteNonNegativeNumber, 0),
		streak: v.optional(v.nullable(finiteNonNegativeNumber), null),
		languages: v.optional(v.array(LanguageStatSchema), [])
	})
});

export type LanguageStat = v.InferOutput<typeof LanguageStatSchema>;
export type ActivityStats = {
	total_seconds: number;
	daily_average: number;
	streak: number | null;
	languages: LanguageStat[];
};
