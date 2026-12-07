import { translate, type Translations } from '@/lib/i18n';
import { usePage } from '@inertiajs/react';
import { vi } from 'vite-plus/test';

const files = import.meta.glob<Translations>('/lang/*/*.json', { eager: true, import: 'default' });

export const locales = ['de', 'en'] as const;

// The translations the server shares, read from the same lang/ files...
function translations(locale: string): Translations {
    return Object.fromEntries(
        Object.entries(files)
            .filter(([path]) => path.startsWith(`/lang/${locale}/`))
            .map(([path, messages]) => [path.slice(`/lang/${locale}/`.length, -'.json'.length), messages]),
    );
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
