import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';

const buildDir = 'build';
const assetsDir = join(buildDir, '_app', 'immutable', 'assets');
const indexPath = join(buildDir, 'index.html');

if (!existsSync(assetsDir) || !existsSync(indexPath)) {
	process.exit(0);
}

const fontFile = readdirSync(assetsDir).find((name) =>
	/^geist-latin-wght-normal\.[^/]+\.woff2$/.test(name)
);

if (!fontFile) {
	console.warn('[preload-font] geist-latin-wght-normal woff2 asset not found; skipping preload.');
	process.exit(0);
}

const href = `/_app/immutable/assets/${fontFile}`;
const tag = `<link rel="preload" as="font" type="font/woff2" href="${href}" crossorigin>`;
const html = readFileSync(indexPath, 'utf8');

if (html.includes(tag)) {
	process.exit(0);
}

const updated = html.replace('</head>', `\t${tag}\n\t</head>`);
if (updated === html) {
	process.exit(0);
}

writeFileSync(indexPath, updated, 'utf8');

const buffer = Buffer.from(updated, 'utf8');
if (existsSync(`${indexPath}.gz`)) {
	writeFileSync(`${indexPath}.gz`, gzipSync(buffer, { level: 9 }));
}
if (existsSync(`${indexPath}.br`)) {
	writeFileSync(
		`${indexPath}.br`,
		brotliCompressSync(buffer, {
			params: { [constants.BROTLI_PARAM_QUALITY]: 11 }
		})
	);
}

console.log(`[preload-font] injected preload for ${href}`);
