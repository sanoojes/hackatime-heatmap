<script lang="ts" module>
	import { cn } from '#lib/utils.js';

	const TOGGLE_BASE =
		"hover:text-foreground aria-pressed:bg-muted focus-visible:border-ring focus-visible:ring-ring/30 aria-invalid:ring-destructive/20 aria-invalid:border-destructive gap-1 rounded-md text-sm font-medium transition-colors [&_svg:not([class*='size-'])]:size-4 group/toggle inline-flex items-center justify-center whitespace-nowrap outline-none hover:bg-muted focus-visible:ring-[3px] disabled:pointer-events-none disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0";

	const TOGGLE_VARIANTS = {
		default: 'bg-transparent',
		outline: 'border-input hover:bg-muted border bg-transparent'
	} as const;

	const TOGGLE_SIZES = {
		default: 'h-8 min-w-8 px-2.5 has-data-[icon=inline-end]:pr-2 has-data-[icon=inline-start]:pl-2',
		sm: 'h-7 min-w-7 px-2.5 has-data-[icon=inline-end]:pr-1.5 has-data-[icon=inline-start]:pl-1.5',
		lg: 'h-9 min-w-9 px-2.5 has-data-[icon=inline-end]:pr-2 has-data-[icon=inline-start]:pl-2'
	} as const;

	export type ToggleVariant = keyof typeof TOGGLE_VARIANTS;
	export type ToggleSize = keyof typeof TOGGLE_SIZES;
	export type ToggleVariants = {
		variant?: ToggleVariant;
		size?: ToggleSize;
	};

	export function toggleVariants({
		variant = 'default',
		size = 'default'
	}: ToggleVariants = {}): string {
		return cn(TOGGLE_BASE, TOGGLE_VARIANTS[variant], TOGGLE_SIZES[size]);
	}
</script>

<script lang="ts">
	import { Toggle as TogglePrimitive } from 'bits-ui';

	let {
		ref = $bindable(null),
		pressed = $bindable(false),
		class: className,
		size = 'default',
		variant = 'default',
		...restProps
	}: TogglePrimitive.RootProps & {
		variant?: ToggleVariant;
		size?: ToggleSize;
	} = $props();
</script>

<TogglePrimitive.Root
	bind:ref
	bind:pressed
	data-slot="toggle"
	class={cn(toggleVariants({ variant, size }), className)}
	{...restProps}
/>
