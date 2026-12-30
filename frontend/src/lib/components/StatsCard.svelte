<script lang="ts">
	import { Button } from '#lib/components/ui/button/index.js';
	import { Skeleton } from '#lib/components/ui/skeleton/index.js';
	import CopyButton from '#lib/components/CopyButton.svelte';
	import IconRefresh from '@tabler/icons-svelte/icons/refresh';
	import type { ActivityStats } from '#lib/schemas/heatmap-settings.js';

	export type StatsState =
		| { status: 'idle' }
		| { status: 'loading' }
		| { status: 'ready'; data: ActivityStats }
		| { status: 'error'; message: string; retryable: boolean };

	interface Props {
		state: StatsState;
		statsUrl: string | null;
		onRetry?: () => void;
	}

	let { state, statsUrl, onRetry }: Props = $props();

	const SKELETON_BARS = [82, 58, 39, 24, 14];

	function formatDuration(seconds: number) {
		const totalSeconds = Math.max(0, Math.round(seconds));
		const hours = Math.floor(totalSeconds / 3600);
		const minutes = Math.floor((totalSeconds % 3600) / 60);
		if (hours > 0) return minutes > 0 ? `${hours}h ${minutes}m` : `${hours}h`;
		if (minutes > 0) return `${minutes}m`;
		return totalSeconds > 0 ? '<1m' : '0m';
	}
</script>

<section
	aria-busy={state.status === 'loading'}
	class="rounded-lg border border-border bg-background"
>
	<div class="flex flex-wrap items-center justify-between gap-3 border-b border-border px-5 py-3.5">
		<div>
			<h2 class="text-sm font-semibold tracking-tight">Activity summary</h2>
			<p class="text-xs text-muted-foreground">Public stats reported by Hackatime</p>
		</div>
		<CopyButton
			text={statsUrl ?? ''}
			label="Copy API URL"
			copiedLabel="URL copied"
			size="xs"
			variant="ghost"
			disabled={state.status !== 'ready' || !statsUrl}
		/>
	</div>

	<div class="px-5 py-5">
		{#if state.status === 'loading' || state.status === 'idle'}
			<div role="status" aria-label="Loading activity stats">
				<div class="grid grid-cols-1 gap-5 sm:grid-cols-3">
					{#each { length: 3 } as _, i (i)}
						<div class="flex flex-col gap-2">
							<Skeleton class="h-3.5 w-20" aria-hidden="true" />
							<Skeleton class="h-7 w-24" aria-hidden="true" />
						</div>
					{/each}
				</div>
				<div class="mt-6 flex flex-col gap-3 border-t border-border pt-5">
					<Skeleton class="h-3.5 w-24" aria-hidden="true" />
					{#each SKELETON_BARS as width, i (i)}
						<div class="flex flex-col gap-1.5">
							<div class="flex items-center justify-between gap-4">
								<Skeleton class="h-3.5 w-24" aria-hidden="true" />
								<Skeleton class="h-3.5 w-16" aria-hidden="true" />
							</div>
							<div class="h-1.5 w-full overflow-hidden rounded-full bg-muted">
								<Skeleton
									class="h-full rounded-full"
									style={`width: ${width}%`}
									aria-hidden="true"
								/>
							</div>
						</div>
					{/each}
				</div>
			</div>
		{:else if state.status === 'error'}
			<div class="flex flex-col items-start gap-3">
				<p class="text-sm text-muted-foreground" role="status">{state.message}</p>
				{#if state.retryable && onRetry}
					<Button variant="outline" size="sm" onclick={onRetry}>
						<IconRefresh data-icon="inline-start" />
						Retry stats
					</Button>
				{/if}
			</div>
		{:else}
			<dl
				class={state.data.streak !== null
					? 'grid grid-cols-1 divide-y divide-border sm:grid-cols-3 sm:divide-x sm:divide-y-0'
					: 'grid grid-cols-1 divide-y divide-border sm:grid-cols-2 sm:divide-x sm:divide-y-0'}
			>
				<div class="pb-4 sm:pr-6 sm:pb-0">
					<dt class="text-xs text-muted-foreground">Total coding time</dt>
					<dd class="mt-1 text-2xl font-semibold tracking-tight tabular-nums">
						{formatDuration(state.data.total_seconds)}
					</dd>
				</div>
				<div class="py-4 sm:px-6 sm:py-0">
					<dt class="text-xs text-muted-foreground">Daily average</dt>
					<dd class="mt-1 text-2xl font-semibold tracking-tight tabular-nums">
						{formatDuration(state.data.daily_average)}
					</dd>
				</div>
				{#if state.data.streak !== null}
					<div class="pt-4 sm:pt-0 sm:pl-6">
						<dt class="text-xs text-muted-foreground">Current streak</dt>
						<dd class="mt-1 text-2xl font-semibold tracking-tight tabular-nums">
							{state.data.streak}
							{state.data.streak === 1 ? 'day' : 'days'}
						</dd>
					</div>
				{/if}
			</dl>

			{#if state.data.languages.length}
				<div class="mt-6 flex flex-col gap-3 border-t border-border pt-5">
					<h3 class="text-xs font-medium text-muted-foreground">Top languages</h3>
					<ul class="flex flex-col gap-3">
						{#each state.data.languages.slice(0, 8) as language (language.name)}
							<li class="flex flex-col gap-1.5">
								<div class="flex items-center justify-between gap-4 text-sm">
									<span class="truncate font-medium">{language.name}</span>
									<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
										{formatDuration(language.total_seconds)} · {Math.round(language.percent)}%
									</span>
								</div>
								<div class="h-1.5 w-full overflow-hidden rounded-full bg-muted">
									<div
										class="h-full rounded-full bg-primary transition-[width] duration-300"
										style={`width: ${Math.min(100, Math.max(0, language.percent))}%`}
									></div>
								</div>
							</li>
						{/each}
					</ul>
				</div>
			{/if}
		{/if}
	</div>
</section>
