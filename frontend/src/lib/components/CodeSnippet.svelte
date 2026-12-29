<script lang="ts">
	import CopyButton from '#lib/components/CopyButton.svelte';
	import { cn } from '#lib/utils.js';

	interface Props {
		code: string;
		class?: string;
	}

	let { code, class: className = '' }: Props = $props();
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
	<CopyButton
		text={code}
		label="Copy"
		copiedLabel="Copied"
		failedLabel="Retry"
		variant="secondary"
		size="sm"
		class="absolute top-2.5 right-2.5"
	/>
</div>
