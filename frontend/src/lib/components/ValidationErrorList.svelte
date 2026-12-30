<script lang="ts">
	import type { ValidationErrorItem } from '#lib/schemas/heatmap-settings.js';

	interface Props {
		errors: ValidationErrorItem[];
		onFocus?: (elementId: string) => void;
	}

	let { errors, onFocus }: Props = $props();
</script>

<ul class="flex flex-col items-start gap-1.5 text-left text-sm">
	{#each errors as error (error.key)}
		<li>
			{#if error.elementId && onFocus}
				<button
					type="button"
					onclick={() => onFocus(error.elementId!)}
					class="underline decoration-muted-foreground underline-offset-4 hover:text-foreground"
				>
					<span class="font-medium">{error.label}:</span>
					{error.message}
				</button>
			{:else}
				<span class="font-medium">{error.label}:</span>
				{error.message}
			{/if}
		</li>
	{/each}
</ul>
