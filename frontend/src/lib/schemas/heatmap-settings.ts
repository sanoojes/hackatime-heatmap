import * as v from 'valibot';

export const GRAPH_TYPES = ['heatmap', 'snake'] as const;
export const YEAR_MODES = ['recent', 'current', 'custom'] as const;
export const THEME_MODES = ['adaptive', 'fixed'] as const;
export const PALETTES = ['github', 'catppuccin'] as const;
export const FIXED_THEMES = ['dark', 'light', 'catppuccin_dark', 'catppuccin_light'] as const;
export const SNAKE_DEFAULT_CELL_SIZE = 14;

const idSchema = v.pipe(
	v.string(),
	v.trim(),
	v.minLength(1, 'Enter a Hackatime ID.'),
	v.maxLength(64, 'Hackatime IDs can be at most 64 characters.'),
	v.regex(/^[a-zA-Z0-9_.-]+$/, 'Use only letters, numbers, underscores, hyphens, and periods.'),
	v.notValues(['.', '..'], 'A period-only ID is not valid.')
);

const timezoneSchema = v.pipe(
	v.string(),
	v.trim(),
	v.minLength(1, 'Enter a timezone.'),
	v.maxLength(64, 'Timezones can be at most 64 characters.'),
	v.check((timezone) => {
		try {
			new Intl.DateTimeFormat('en-US', { timeZone: timezone }).format();
			return true;
		} catch {
			return false;
		}
	}, 'Enter a valid IANA timezone, such as Europe/London.')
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
	v.regex(
		/^(?:#(?:[\da-f]{3,4}|[\da-f]{6}|[\da-f]{8})|[a-z]{1,32})$/i,
		'Use a hex color or an alphabetic CSS color name.'
	)
);

export const HeatmapSettingsSchema = v.object({
	graphType: v.optional(v.picklist(GRAPH_TYPES), 'heatmap'),
	id: v.optional(idSchema, '1'),
	yearMode: v.optional(v.picklist(YEAR_MODES), 'recent'),
	customYear: v.optional(
		integerStringRange(2010, 2100, 'Year'),
		() => new Date().getFullYear().toString()
	),
	themeMode: v.optional(v.picklist(THEME_MODES), 'adaptive'),
	palette: v.optional(v.picklist(PALETTES), 'github'),
	fixedTheme: v.optional(v.picklist(FIXED_THEMES), 'dark'),
	useAutoTimezone: v.optional(v.boolean(), false),
	timezone: v.optional(timezoneSchema, 'UTC'),
	cellSize: v.optional(integerStringRange(1, 50, 'Cell size'), '10'),
	padding: v.optional(integerStringRange(0, 20, 'Cell gap'), '3'),
	rounding: v.optional(integerStringRange(0, 100, 'Corner rounding'), '20'),
	labels: v.optional(v.boolean(), false),
	ranges: rangesSchema,
	dotSize: v.optional(integerStringRange(1, 40, 'Dot size'), '10'),
	speed: v.optional(integerStringRange(20, 1000, 'Step speed'), '120'),
	snakeColor: v.optional(snakeColorSchema, '#7c3aed')
});

export type GraphType = (typeof GRAPH_TYPES)[number];
export type YearMode = (typeof YEAR_MODES)[number];
export type ThemeMode = (typeof THEME_MODES)[number];
export type Palette = (typeof PALETTES)[number];
export type FixedTheme = (typeof FIXED_THEMES)[number];
export type HeatmapSettingsInput = v.InferInput<typeof HeatmapSettingsSchema>;
export type HeatmapSettingsOutput = v.InferOutput<typeof HeatmapSettingsSchema>;