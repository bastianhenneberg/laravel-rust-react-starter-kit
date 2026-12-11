import { translate, type Translations } from '@/lib/i18n';
import { usePage } from '@inertiajs/react';
import { vi } from 'vite-plus/test';

const files = import.meta.glob<Translations>('/lang/*/*.json', { eager: true, import: 'default' });
const sets = import.meta.glob<Translations>('/lang/*/*/*.json', { eager: true, import: 'default' });

export const locales = ['de', 'en'] as const;

function layOver(lower: Translations, upper: Translations): Translations {
    const merged = { ...lower };
    for (const [key, value] of Object.entries(upper)) {
        const below = merged[key];
        merged[key] = typeof value === 'object' && typeof below === 'object' ? layOver(below, value) : value;
    }

    return merged;
}

// The translations the server shares, read from the same lang/ files: each group with the same group of every text
// set laid over it, as the default build, which has all its features, loads them...
function translations(locale: string): Translations {
    const groups: Record<string, Translations> = {};
    const name = (path: string) => path.slice(path.lastIndexOf('/') + 1, -'.json'.length);
    for (const [path, messages] of Object.entries(files)) {
        if (path.startsWith(`/lang/${locale}/`)) {
            groups[name(path)] = messages;
        }
    }
    for (const [path, messages] of Object.entries(sets)) {
        if (path.startsWith(`/lang/${locale}/`)) {
            groups[name(path)] = layOver(groups[name(path)] ?? {}, messages);
        }
    }

    return groups;
}

export function text(locale: string, key: string, replace?: Record<string, string | number>) {
    return translate(translations(locale), locale, key, replace);
}

export function setPage(locale: string, props: Record<string, unknown> = {}, flash: Record<string, unknown> = {}) {
    vi.mocked(usePage).mockReturnValue({
        component: 'test',
        url: '/',
        version: null,
        flash,
        props: {
            locale,
            translations: translations(locale),
            errors: {},
            links: { home: '/', profile: '/profile', logout: '/logout' },
            ...props,
        },
    } as unknown as ReturnType<typeof usePage>);
}

/** A text of a package's own wording, from its `messages`, as its pages show it in `locale`. */
export function wording(
    messages: Record<string, Record<string, string>>,
    locale: string,
    key: string,
    replace: Record<string, string | number> = {},
) {
    return Object.entries(replace).reduce(
        (result, [name, value]) => result.replaceAll(`:${name}`, String(value)),
        messages[locale]?.[key] ?? key,
    );
}
