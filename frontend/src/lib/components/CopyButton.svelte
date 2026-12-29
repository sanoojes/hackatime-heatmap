<script lang="ts">
	import { Button, type ButtonProps } from '#lib/components/ui/button/index.js';

	interface Props {
		text: string;
		label?: string;
		copiedLabel?: string;
		failedLabel?: string;
		ariaLabel?: string;
		variant?: ButtonProps['variant'];
		size?: ButtonProps['size'];
		disabled?: boolean;
		class?: string;
	}

	let {
		text,
		label = 'Copy',
		copiedLabel = 'Copied',
		failedLabel = 'Copy failed',
		ariaLabel,
		variant = 'outline',
		size = 'default',
		disabled = false,
		class: className
	}: Props = $props();

	let state = $state<'idle' | 'copied' | 'failed'>('idle');
	let resetTimer: ReturnType<typeof setTimeout> | undefined;

	async function handleCopy() {
		try {
			await navigator.clipboard.writeText(text);
			state = 'copied';
		} catch {
			state = 'failed';
		}
		if (resetTimer) clearTimeout(resetTimer);
		resetTimer = setTimeout(() => {
			state = 'idle';
		}, 1800);
	}

	$effect(() => () => {
		if (resetTimer) clearTimeout(resetTimer);
	});

	let currentLabel = $derived(
		state === 'copied' ? copiedLabel : state === 'failed' ? failedLabel : label
	);
</script>

<Button
	type="button"
	{variant}
	{size}
	{disabled}
	class={className}
	onclick={handleCopy}
	aria-label={ariaLabel}
>
	{currentLabel}
</Button>
<span class="sr-only" aria-live="polite">
	{#if state === 'copied'}
		Copied to clipboard.
	{:else if state === 'failed'}
		Could not copy to clipboard.
	{/if}
</span>
