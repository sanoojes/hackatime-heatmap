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
	let resetTimer: ReturnType<typeof setTimeout> | undefined;

	async function copyCode() {
		try {
			await navigator.clipboard.writeText(code);
			copied = true;
			copyFailed = false;
		} catch {
			copied = false;
			copyFailed = true;
		}

		if (resetTimer) clearTimeout(resetTimer);
		resetTimer = setTimeout(() => {
			copied = false;
			copyFailed = false;
		}, 1800);
	}

	$effect(() => () => {
		if (resetTimer) clearTimeout(resetTimer);
	});
</script>

<div class={cn('relative', className)}>
	<!-- svelte-ignore a11y_no_noninteractive_tabindex -- the scrollable code block needs keyboard focus. -->
	<pre
		role="region"
		aria-label="Embed code"
		tabindex="0"
		class="overflow-x-auto rounded-md border bg-muted p-4 pr-20 text-xs leading-6 sm:text-sm"
	><code
			>{code}</code
		></pre>
	<Button
		type="button"
		onclick={copyCode}
		variant="secondary"
		size="sm"
		class="absolute top-2.5 right-2.5"
	>
		{copied ? 'Copied' : copyFailed ? 'Retry' : 'Copy'}
	</Button>
	<span class="sr-only" aria-live="polite">
		{copied ? 'Embed code copied.' : copyFailed ? 'Could not copy embed code.' : ''}
	</span>
</div>
