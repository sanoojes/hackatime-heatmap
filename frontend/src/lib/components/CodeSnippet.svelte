<script lang="ts">
	import CopyButton from '#lib/components/CopyButton.svelte';
	import { cn } from '#lib/utils.js';

	export type SnippetTab = {
		id: string;
		label: string;
		code: string;
	};

	interface Props {
		code?: string;
		tabs?: SnippetTab[];
		activeTab?: string;
		onTabChange?: (id: string) => void;
		ariaLabel?: string;
		class?: string;
	}

	let {
		code = '',
		tabs = [],
		activeTab = $bindable(''),
		onTabChange,
		ariaLabel = 'Embed code',
		class: className = ''
	}: Props = $props();

	let currentTab = $derived(
		tabs.length ? (tabs.find((tab) => tab.id === activeTab) ?? tabs[0]) : null
	);
	let displayedCode = $derived(currentTab ? currentTab.code : code);

	function selectTab(id: string) {
		activeTab = id;
		onTabChange?.(id);
	}
</script>

<div class={cn('overflow-hidden rounded-lg border border-border bg-surface-subtle', className)}>
	<div
		class="flex items-center justify-between gap-2 border-b border-border bg-background/60 px-2 py-1.5"
	>
		{#if tabs.length}
			<div class="flex items-center gap-0.5" role="tablist" aria-label="Snippet format">
				{#each tabs as tab (tab.id)}
					<button
						type="button"
						role="tab"
						aria-selected={currentTab?.id === tab.id}
						onclick={() => selectTab(tab.id)}
						class={cn(
							'rounded-md px-2.5 py-1 text-xs font-medium whitespace-nowrap transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/40',
							currentTab?.id === tab.id
								? 'bg-background text-foreground shadow-xs ring-1 ring-border dark:bg-secondary dark:shadow-none'
								: 'text-muted-foreground hover:text-foreground'
						)}
					>
						{tab.label}
					</button>
				{/each}
			</div>
		{:else}
			<span class="px-1.5 text-xs font-medium text-muted-foreground">{ariaLabel}</span>
		{/if}

		<CopyButton
			text={displayedCode}
			label="Copy"
			copiedLabel="Copied"
			failedLabel="Retry"
			variant="ghost"
			size="xs"
			disabled={!displayedCode}
		/>
	</div>

	<!-- svelte-ignore a11y_no_noninteractive_tabindex -- scrollable code block needs keyboard focus. -->
	<pre
		role="region"
		aria-label={currentTab ? `${currentTab.label} embed code` : ariaLabel}
		tabindex="0"
		class="overflow-x-auto px-4 py-3.5 font-mono text-xs leading-6 text-foreground/90 outline-none focus-visible:ring-2 focus-visible:ring-ring/40 focus-visible:ring-inset"><code
			>{displayedCode}</code
		></pre>
</div>
