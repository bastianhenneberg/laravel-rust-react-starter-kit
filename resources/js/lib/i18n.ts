import { type SharedData } from '@/types';
import { type ToastKey as AuthenticationToast, toasts as authentication } from '@/vendor/authentication/toasts';
import { type ToastKey as McpToast, toasts as mcp } from '@/vendor/mcp-access/toasts';
import { type ToastKey as MonitorToast, toasts as monitor } from '@/vendor/monitor/toasts';
import { type ToastKey as OAuthToast, toasts as oauth } from '@/vendor/oauth/toasts';
import { type ToastKey as PermissionsToast, toasts as permissions } from '@/vendor/permissions/toasts';
import { type ToastKey as TenantsToast, toasts as tenants } from '@/vendor/multi-tenant/toasts';
import { usePage } from '@inertiajs/react';

import { choose, type Message, written } from './choose';

import type app from '../../../lang/en/app.json';
import type auth from '../../../lang/en/auth.json';
import type mcpApp from '../../../lang/en/mcp/app.json';
import type mcpPermissionLabels from '../../../lang/en/mcp/permissions.json';
import type monitorApp from '../../../lang/en/monitor/app.json';
import type notesApp from '../../../lang/en/notes/app.json';
import type notesPermissionLabels from '../../../lang/en/notes/permissions.json';
import type oauthApp from '../../../lang/en/oauth/app.json';
import type permissionLabels from '../../../lang/en/permissions.json';
import type tenancyApp from '../../../lang/en/tenancy/app.json';

export type Translations = { [key: string]: string | Translations };

// The names a plural message gives its texts: the CLDR forms, exact numbers, and the language a message from a
// fallback came from.
type PluralForm = 'zero' | 'one' | 'two' | 'few' | 'many' | 'other' | `=${number}` | '@locale';

type IsPlural<Value> =
    Value extends Readonly<Record<string, string>>
        ? [Exclude<keyof Value, PluralForm>] extends [never]
            ? true
            : false
        : false;

// A text's key when `Leaf` is 'text', a plural message's when it is 'plural': a plural message is one key, read
// with `choice`, not a group of `one` and `other`.
type Keys<Group, Prefix extends string, Leaf extends 'text' | 'plural'> = {
    [Key in keyof Group & string]: Group[Key] extends string
        ? Leaf extends 'text'
            ? `${Prefix}.${Key}`
            : never
        : IsPlural<Group[Key]> extends true
          ? Leaf extends 'plural'
              ? `${Prefix}.${Key}`
              : never
          : Keys<Group[Key], `${Prefix}.${Key}`, Leaf>;
}[keyof Group & string];

// The groups the server shares with every page (see `handle_inertia_requests.rs`), with what the text sets of the
// features lay over them, and the packages' own wording; a misspelled key fails the type check.
/** A plural message's key, read with `choice`. */
export type PluralKey = Keys<typeof app, 'app', 'plural'>;

export type TranslationKey =
    | Keys<typeof app, 'app', 'text'>
    | Keys<typeof mcpApp, 'app', 'text'>
    | Keys<typeof monitorApp, 'app', 'text'>
    | Keys<typeof notesApp, 'app', 'text'>
    | Keys<typeof oauthApp, 'app', 'text'>
    | Keys<typeof tenancyApp, 'app', 'text'>
    | Keys<typeof auth, 'auth', 'text'>
    | Keys<typeof permissionLabels, 'permissions', 'text'>
    | Keys<typeof notesPermissionLabels, 'permissions', 'text'>
    | Keys<typeof mcpPermissionLabels, 'permissions', 'text'>
    | PermissionsToast
    | McpToast
    | MonitorToast
    | OAuthToast
    | TenantsToast
    | AuthenticationToast;

type Replace = Record<string, string | number>;

export function lookUp(translations: Translations | undefined, key: string) {
    let found: string | Translations | undefined = translations;

    for (const segment of key.split('.')) {
        found = typeof found === 'object' ? found[segment] : undefined;
    }

    return found;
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

/** Whether `found` is a message `choose` can pick from: a text, or a group of texts only. */
export function isMessage(found: string | Translations | undefined): found is Message {
    return (
        typeof found === 'string' ||
        (typeof found === 'object' && Object.values(found).every((text) => typeof text === 'string'))
    );
}

export function useTranslation() {
    const { translations, locale } = usePage().props;

    return {
        locale,
        t: (key: TranslationKey, replace?: Replace) => translate(translations, locale, key, replace),
        /** The text of a plural message for `count`, which it fills in as `:count`, written in the page's language. */
        choice: (key: PluralKey, count: number, replace: Replace = {}) => {
            const found = lookUp(translations, key);
            const message = isMessage(found) ? found : key;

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
