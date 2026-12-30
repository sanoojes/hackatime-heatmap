import tailwindcss from '@tailwindcss/vite';
import adapter from '@sveltejs/adapter-static';
import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig, loadEnv } from 'vite';

export default defineConfig(({ mode }) => {
	const env = loadEnv(mode, '.', '');
	const apiHost = env.VITE_API_ORIGIN
		? (new URL(env.VITE_API_ORIGIN).host as
				| `${string}.${string}`
				| `localhost:${number}`
				| 'localhost')
		: mode === 'development'
			? ('localhost:8282' as const)
			: null;

	return {
		plugins: [
			tailwindcss(),
			sveltekit({
				adapter: adapter({
					pages: 'build',
					assets: 'build',
					fallback: 'index.html',
					precompress: true,
					strict: true
				}),
				csp: {
					mode: 'auto',
					directives: {
						'connect-src': ['self', 'https://hackatime.hackclub.com'],
						'img-src': ['self', ...(apiHost ? [apiHost] : [])]
					}
				}
			})
		]
	};
});
