<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';

	interface Props {
		code: string;
		class?: string;
	}

	let { code, class: className = '' }: Props = $props();
	let copied = $state(false);
	let copyFailed = $state(false);

	async function copyCode() {
		try {
			await navigator.clipboard.writeText(code);
			copied = true;
			copyFailed = false;
		} catch {
			copied = false;
			copyFailed = true;
		}

		setTimeout(() => {
			copied = false;
			copyFailed = false;
		}, 1800);
	}
</script>

<div class={cn('relative', className)}>
	<pre
		class="overflow-x-auto rounded-md border bg-muted p-4 pr-20 text-xs leading-6 text-foreground sm:text-sm"><code
			>{code}</code
		></pre>
	<Button
		type="button"
		onclick={copyCode}
		variant="secondary"
		class="absolute top-3 right-3 h-7 px-2 text-xs"
		aria-label={copied ? 'Code copied' : copyFailed ? 'Copy failed' : 'Copy embed code'}
	>
		{copied ? 'Copied' : copyFailed ? 'Try again' : 'Copy'}
	</Button>
	<span class="sr-only" aria-live="polite">
		{copied ? 'Embed code copied.' : copyFailed ? 'Could not copy embed code.' : ''}
	</span>
</div>
