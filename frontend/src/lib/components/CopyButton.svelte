<script lang="ts">
	import { Button, type ButtonProps } from '#lib/components/ui/button/index.js';
	import { cn } from '#lib/utils.js';
	import IconAlertTriangle from '@tabler/icons-svelte/icons/alert-triangle';
	import IconCheck from '@tabler/icons-svelte/icons/check';
	import IconCopy from '@tabler/icons-svelte/icons/copy';

	interface Props {
		text: string;
		label?: string;
		copiedLabel?: string;
		failedLabel?: string;
		ariaLabel?: string;
		variant?: ButtonProps['variant'];
		size?: ButtonProps['size'];
		disabled?: boolean;
		showIcon?: boolean;
		class?: string;
	}

	let {
		text,
		label = 'Copy',
		copiedLabel = 'Copied',
		failedLabel = 'Retry',
		ariaLabel,
		variant = 'outline',
		size = 'default',
		disabled = false,
		showIcon = true,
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
	class={cn(
		state === 'copied' && 'border-primary/40 text-primary hover:text-primary',
		state === 'failed' && 'border-destructive/40 text-destructive hover:text-destructive',
		className
	)}
	onclick={handleCopy}
	aria-label={ariaLabel}
>
	{#if showIcon}
		{#if state === 'copied'}
			<IconCheck data-icon="inline-start" />
		{:else if state === 'failed'}
			<IconAlertTriangle data-icon="inline-start" />
		{:else}
			<IconCopy data-icon="inline-start" />
		{/if}
	{/if}
	{currentLabel}
</Button>
<span class="sr-only" aria-live="polite">
	{#if state === 'copied'}
		Copied to clipboard.
	{:else if state === 'failed'}
		Could not copy to clipboard.
	{/if}
</span>
