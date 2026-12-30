<script lang="ts" module>
	import { cn, type WithElementRef } from '#lib/utils.js';
	import type { HTMLAttributes } from 'svelte/elements';

	const EMPTY_MEDIA_BASE =
		'mb-2 flex shrink-0 items-center justify-center [&_svg]:pointer-events-none [&_svg]:shrink-0';

	const EMPTY_MEDIA_VARIANTS = {
		default: 'bg-transparent',
		icon: "bg-muted text-foreground flex size-10 shrink-0 items-center justify-center rounded-xl [&_svg:not([class*='size-'])]:size-5"
	} as const;

	export type EmptyMediaVariant = keyof typeof EMPTY_MEDIA_VARIANTS;

	export function emptyMediaVariants({
		variant = 'default'
	}: {
		variant?: EmptyMediaVariant;
	} = {}): string {
		return cn(EMPTY_MEDIA_BASE, EMPTY_MEDIA_VARIANTS[variant]);
	}
</script>

<script lang="ts">
	let {
		ref = $bindable(null),
		class: className,
		children,
		variant = 'default',
		...restProps
	}: WithElementRef<HTMLAttributes<HTMLDivElement>> & { variant?: EmptyMediaVariant } = $props();
</script>

<div
	bind:this={ref}
	data-slot="empty-icon"
	data-variant={variant}
	class={cn(emptyMediaVariants({ variant }), className)}
	{...restProps}
>
	{@render children?.()}
</div>
