import type { AnyTheme, FixedTheme, Palette } from '#lib/schemas/heatmap-settings.js';

export type PaletteVisual = {
	label: string;
	colors: readonly [string, string, string, string, string];
	backdrop: string;
	border: string;
	skeleton: string;
	isDark: boolean;
};

/** Exact RGB stops mirrored from src/palette.rs so swatches and backdrops stay truthful. */
export const FIXED_PALETTE_VISUALS: Record<FixedTheme, PaletteVisual> = {
	light: {
		label: 'GitHub light',
		colors: ['#ebedf0', '#9be9a8', '#40c463', '#30a14e', '#216e39'],
		backdrop: '#ffffff',
		border: 'rgba(27, 31, 36, 0.12)',
		skeleton: '#eaeef2',
		isDark: false
	},
	dark: {
		label: 'GitHub dark',
		colors: ['#161b22', '#004529', '#006d32', '#26a641', '#39d353'],
		backdrop: '#0d1117',
		border: 'rgba(240, 246, 252, 0.12)',
		skeleton: '#21262d',
		isDark: true
	},
	catppuccin_light: {
		label: 'Catppuccin Latte',
		colors: ['#ccd0da', '#40a02b', '#df8e1d', '#fe640b', '#d20f39'],
		backdrop: '#eff1f5',
		border: 'rgba(76, 79, 105, 0.16)',
		skeleton: '#dce0e8',
		isDark: false
	},
	catppuccin_dark: {
		label: 'Catppuccin Mocha',
		colors: ['#313244', '#a6e3a1', '#f9e2af', '#fab387', '#f38ba8'],
		backdrop: '#1e1e2e',
		border: 'rgba(205, 214, 244, 0.14)',
		skeleton: '#313244',
		isDark: true
	}
};

export const ADAPTIVE_PALETTE_VISUALS: Record<
	Palette,
	{ label: string; light: FixedTheme; dark: FixedTheme }
> = {
	github: { label: 'GitHub', light: 'light', dark: 'dark' },
	catppuccin: { label: 'Catppuccin', light: 'catppuccin_light', dark: 'catppuccin_dark' }
};

export function resolveFixedTheme(theme: AnyTheme, viewerMode: 'light' | 'dark'): FixedTheme {
	if (theme === 'auto') return viewerMode === 'dark' ? 'dark' : 'light';
	if (theme === 'catppuccin') return viewerMode === 'dark' ? 'catppuccin_dark' : 'catppuccin_light';
	return theme;
}

export function isAdaptiveTheme(theme: AnyTheme): boolean {
	return theme === 'auto' || theme === 'catppuccin';
}
