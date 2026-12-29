export const SITE_NAME = 'Hackatime Heatmap';
export const AUTHOR_NAME = 'Sanooj';
export const AUTHOR_URL = 'https://sanooj.uk/';
export const ORIGINAL_AUTHOR = 'ImShyMike';
export const ORIGINAL_REPO_URL = 'https://github.com/ImShyMike/hackatime-heatmap';
export const HACKATIME_URL = 'https://hackatime.hackclub.com';

export const API_ORIGIN =
	import.meta.env.VITE_API_ORIGIN ??
	(import.meta.env.PROD
		? typeof window !== 'undefined'
			? window.location.origin
			: 'https://hackatime-heatmap-preview.sanooj.uk'
		: 'http://localhost:8282');

export const PUBLIC_STATS_ORIGIN = `${HACKATIME_URL}/api/v1/users`;
