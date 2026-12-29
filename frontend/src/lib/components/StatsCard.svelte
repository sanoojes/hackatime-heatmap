<script lang="ts">
	import * as Card from '#lib/components/ui/card/index.js';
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

<Card.Root aria-busy={state.status === 'loading'}>
	<Card.Header>
		<Card.Title>Activity stats</Card.Title>
		<Card.Description>From Hackatime’s public stats API.</Card.Description>
		<Card.Action>
			<CopyButton
				text={statsUrl ?? ''}
				label="Copy stats link"
				size="sm"
				disabled={state.status !== 'ready' || !statsUrl}
			/>
		</Card.Action>
	</Card.Header>
	<Card.Content class="min-h-24">
		{#if state.status === 'loading' || state.status === 'idle'}
			<div role="status" aria-label="Loading activity stats">
				<div class="grid grid-cols-1 gap-4 sm:grid-cols-3">
					{#each { length: 3 } as _, i (i)}
						<div class="flex flex-col gap-2 rounded-md border p-4">
							<Skeleton class="h-4 w-24" aria-hidden="true" />
							<Skeleton class="h-8 w-20" aria-hidden="true" />
						</div>
					{/each}
				</div>
				<div class="mt-6 flex flex-col gap-3">
					<Skeleton class="h-4 w-28" aria-hidden="true" />
					{#each SKELETON_BARS as width, i (i)}
						<div class="flex flex-col gap-1.5">
							<div class="flex items-center justify-between gap-4">
								<Skeleton class="h-4 w-24" aria-hidden="true" />
								<Skeleton class="h-4 w-16" aria-hidden="true" />
							</div>
							<div class="h-1.5 w-full overflow-hidden rounded-full bg-muted">
								<Skeleton class="h-full rounded-full" style={`width: ${width}%`} aria-hidden="true" />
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
					? 'grid grid-cols-1 gap-4 sm:grid-cols-3'
					: 'grid grid-cols-1 gap-4 sm:grid-cols-2'}
			>
				<div class="rounded-md border p-4">
					<dt class="text-sm text-muted-foreground">Coding time</dt>
					<dd class="mt-1 text-2xl font-semibold tabular-nums">
						{formatDuration(state.data.total_seconds)}
					</dd>
				</div>
				<div class="rounded-md border p-4">
					<dt class="text-sm text-muted-foreground">Daily average</dt>
					<dd class="mt-1 text-2xl font-semibold tabular-nums">
						{formatDuration(state.data.daily_average)}
					</dd>
				</div>
				{#if state.data.streak !== null}
					<div class="rounded-md border p-4">
						<dt class="text-sm text-muted-foreground">Streak</dt>
						<dd class="mt-1 text-2xl font-semibold tabular-nums">
							{state.data.streak} {state.data.streak === 1 ? 'day' : 'days'}
						</dd>
					</div>
				{/if}
			</dl>

			{#if state.data.languages.length}
				<div class="mt-6 flex flex-col gap-3">
					<h2 class="text-sm font-medium">Top languages</h2>
					<ul class="flex flex-col gap-3">
						{#each state.data.languages as language (language.name)}
							<li class="flex flex-col gap-1.5">
								<div class="flex items-center justify-between gap-4 text-sm">
									<span class="truncate font-medium">{language.name}</span>
									<span class="shrink-0 text-muted-foreground tabular-nums">
										{formatDuration(language.total_seconds)} · {Math.round(language.percent)}%
									</span>
								</div>
								<div class="h-1.5 w-full overflow-hidden rounded-full bg-muted">
									<div
										class="h-full rounded-full bg-primary"
										style={`width: ${Math.min(100, Math.max(0, language.percent))}%`}
									></div>
								</div>
							</li>
						{/each}
					</ul>
				</div>
			{/if}
		{/if}
	</Card.Content>
</Card.Root>