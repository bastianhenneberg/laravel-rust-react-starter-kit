import { type SharedData } from '@/types';
import { type ToastKey as AuthenticationToast, toasts as authentication } from '@/vendor/authentication/toasts';
import { type ToastKey as McpToast, toasts as mcp } from '@/vendor/mcp-access/toasts';
import { type ToastKey as MonitorToast, toasts as monitor } from '@/vendor/monitor/toasts';
import { type ToastKey as OAuthToast, toasts as oauth } from '@/vendor/oauth/toasts';
import { type ToastKey as PermissionsToast, toasts as permissions } from '@/vendor/permissions/toasts';
import { type ToastKey as TenantsToast, toasts as tenants } from '@/vendor/multi-tenant/toasts';
import { usePage } from '@inertiajs/react';

import { choose, type Message, written } from './choose';

import type texts from '../../../lang/en.json';

/** The texts of the app by their whole key, `app.users.title`; a plural message is one key with its forms. */
export type Translations = Record<string, Message>;

// What `lang/en.json` holds under whole keys, not the names of fields in validation messages, which go by their English
// text. A misspelled key fails the type check.
type Key = Extract<keyof typeof texts, `${'app' | 'auth' | 'permissions'}.${string}`>;

/** A plural message's key, read with `choice`. */
export type PluralKey = { [K in Key]: (typeof texts)[K] extends string ? never : K }[Key];

/** The key of a text the pages show: the app's, or a package's own wording. */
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
        /** The text of a plural message for `count`, which it fills in as `:count`, written in the page's language. */
        choice: (key: PluralKey, count: number, replace: Replace = {}) => {
            const message = lookUp(translations, key) ?? key;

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
