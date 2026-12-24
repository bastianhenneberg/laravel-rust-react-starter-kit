import { type Message } from '@/lib/choose';
import { translate, type Translations } from '@/lib/i18n';
import { usePage } from '@inertiajs/react';
import { vi } from 'vite-plus/test';

type Group = { [key: string]: string | Group };

const files = import.meta.glob<Group>('/lang/*/*.json', { eager: true, import: 'default' });
const sets = import.meta.glob<Group>('/lang/*/*/*.json', { eager: true, import: 'default' });

const whole = import.meta.glob<Translations>('/lang/*.json', { eager: true, import: 'default' });

export const locales = ['de', 'en'] as const;

const pluralForm = /^(?:zero|one|two|few|many|other|=\d+|@locale)$/;

function isPlural(group: Group): group is Record<string, string> {
    const forms = Object.keys(group);

    return forms.length > 0 && forms.every((form) => pluralForm.test(form));
}

function flat(group: Group, prefix: string): [string, Message][] {
    return Object.entries(group).flatMap(([key, value]): [string, Message][] =>
        typeof value === 'string' || isPlural(value) ? [[prefix + key, value]] : flat(value, `${prefix}${key}.`),
    );
}

// The translations the server shares, read from the same lang/ files: each text under its whole key, the groups of
// the text sets laid over the app's, as the default build, which has all its features, loads them, and over them all
// `lang/<locale>.json`.
function translations(locale: string): Translations {
    const inGroups = [...Object.entries(files), ...Object.entries(sets)]
        .filter(([path]) => path.startsWith(`/lang/${locale}/`))
        .flatMap(([path, group]) => flat(group, `${path.slice(path.lastIndexOf('/') + 1, -'.json'.length)}.`));

    return { ...Object.fromEntries(inGroups), ...whole[`/lang/${locale}.json`] };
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
