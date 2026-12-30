<script lang="ts">
	import { cn } from '#lib/utils.js';

	interface Props {
		colors: readonly [string, string, string, string, string];
		size?: 'sm' | 'md';
		class?: string;
	}

	let { colors, size = 'sm', class: className }: Props = $props();
</script>

<span class={cn('inline-flex shrink-0 items-center gap-0.5', className)} aria-hidden="true">
	{#each colors as color, index (index)}
		<span
			class={cn(
				'rounded-[2px] ring-1 ring-black/10 ring-inset dark:ring-white/10',
				size === 'sm' ? 'size-2.5' : 'size-3'
			)}
			style:background-color={color}
		></span>
	{/each}
</span>
