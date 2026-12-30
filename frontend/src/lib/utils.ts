import type { ClassValue } from 'svelte/elements';

type CnInput = ClassValue | boolean | null | undefined;

function appendClass(input: CnInput, current: string): string {
	if (!input) return current;
	if (typeof input === 'string' || typeof input === 'number' || typeof input === 'bigint') {
		return current ? `${current} ${input}` : String(input);
	}
	if (Array.isArray(input)) {
		let next = current;
		for (let i = 0; i < input.length; i++) {
			next = appendClass(input[i], next);
		}
		return next;
	}
	if (typeof input === 'object') {
		let next = current;
		for (const key in input) {
			if (Object.hasOwn(input, key) && (input as Record<string, unknown>)[key]) {
				next = next ? `${next} ${key}` : key;
			}
		}
		return next;
	}
	return current;
}

export function cn(...inputs: CnInput[]): string {
	let result = '';
	for (let i = 0; i < inputs.length; i++) {
		result = appendClass(inputs[i], result);
	}
	return result;
}

// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type WithoutChild<T> = T extends { child?: any } ? Omit<T, 'child'> : T;
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export type WithoutChildren<T> = T extends { children?: any } ? Omit<T, 'children'> : T;
export type WithoutChildrenOrChild<T> = WithoutChildren<WithoutChild<T>>;
export type WithElementRef<T, U extends HTMLElement = HTMLElement> = T & { ref?: U | null };
