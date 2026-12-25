import { type SharedData } from '@/types';
import { type ToastKey as AuthenticationToast, toasts as authentication } from '@/vendor/authentication/toasts';
import { type ToastKey as McpToast, toasts as mcp } from '@/vendor/mcp-access/toasts';
import { type ToastKey as MonitorToast, toasts as monitor } from '@/vendor/monitor/toasts';
import { type ToastKey as OAuthToast, toasts as oauth } from '@/vendor/oauth/toasts';
import { type ToastKey as PermissionsToast, toasts as permissions } from '@/vendor/permissions/toasts';
import { type ToastKey as TenantsToast, toasts as tenants } from '@/vendor/multi-tenant/toasts';
import { usePage } from '@inertiajs/react';

import { choose, type Message, written } from './choose';

import type texts from '../../../lang/de.json';

/** The texts of the page's language by their English, which is the key; a plural message by its English plural. */
export type Translations = Record<string, Message>;

// English needs no file, so `lang/de.json` says which texts there are: a misspelled or untranslated one fails the type
// check.
type Key = keyof typeof texts;

/** The English plural of a message that depends on a number, read with `choice`. */
export type PluralKey = { [K in Key]: (typeof texts)[K] extends string ? never : K }[Key];

/** A text the pages show, by its English, or the key of a toast in a package's own wording. */
export type TranslationKey =
    | Exclude<Key, PluralKey>
    | PermissionsToast
    | McpToast
    | MonitorToast
    | OAuthToast
    | TenantsToast
    | AuthenticationToast;

type Replace = Record<string, string | number>;

export function lookUp(translations: Translations, key: string): Message | undefined {
    return Object.hasOwn(translations, key) ? translations[key] : undefined;
}

function find(translations: Translations, locale: string, key: string) {
    const found = lookUp(translations, key);

    if (typeof found === 'string') {
        return found;
    }

    // Packages bring the wording of the toasts they flash; the application's shared
    // translations override it under the same key.
    const language = locale.split('-')[0];
    const packaged: Record<string, string> = {
        ...inLanguage(permissions, language),
        ...inLanguage(mcp, language),
        ...inLanguage(monitor, language),
        ...inLanguage(authentication, language),
        ...inLanguage(oauth, language),
        ...inLanguage(tenants, language),
    };

    return Object.hasOwn(packaged, key) ? packaged[key] : undefined;
}

/** A package's toasts in `language`, or in English when it has none: only its own, never what an object inherits. */
function inLanguage<Texts>(toasts: Record<string, Texts>, language: string) {
    return Object.hasOwn(toasts, language) ? toasts[language] : toasts.en;
}

export function fill(text: string, replace: Replace) {
    return Object.entries(replace).reduce(
        (result, [name, value]) => result.replaceAll(`:${name}`, String(value)),
        text,
    );
}

export function translate(translations: Translations, locale: string, key: string, replace: Replace = {}) {
    return fill(find(translations, locale, key) ?? key, replace);
}

export function useTranslation() {
    const { translations, locale } = usePage().props;

    return {
        locale,
        t: (key: TranslationKey, replace?: Replace) => translate(translations, locale, key, replace),
        /** The text for `count` of what English says in `one` and `other`; `:count` is written in the page's language. */
        choice: (count: number, one: string, other: PluralKey, replace: Replace = {}) => {
            const message = lookUp(translations, other) ?? { '@locale': 'en', one, other };

            return fill(choose(message, count, locale), { count: written(count, message, locale), ...replace });
        },
    };
}

/** A page's place in the header, as its `layout`: the page's title, translated with the page's props. */
export function breadcrumb(title: TranslationKey) {
    return ({ translations, locale }: SharedData) => ({
        breadcrumbs: [{ title: translate(translations, locale, title) }],
    });
}
