import { type Translations } from '@/lib/i18n';
import { messages as mcpWording } from '@/vendor/mcp-access/i18n';
import { messages as permissionsWording } from '@/vendor/permissions/i18n';
import { globSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vite-plus/test';

// The pages' keys are checked by the type check; these are the texts it can't see...
const files = import.meta.glob<Translations>('/lang/*/*.json', { eager: true, import: 'default' });

// Read from disk, not through import.meta.glob, which knip would count as importing every file it names. The
// tests are left out: they must not keep a text alive.
function read(patterns: string[]) {
    return globSync(patterns)
        .filter((path) => !path.split('/').includes('tests'))
        .map((path) => ({ path, source: readFileSync(path, 'utf8') }));
}

const server = read(['src/**/*.rs', 'packages/*/src/**/*.rs', 'resources/views/**/*.html']);
const pages = read(['resources/js/**/*.{ts,tsx}']);

// A plural message is one key, whose forms differ between languages: German has `one` and `other`, Polish also
// `few` and `many`. A message from a fallback language names it under `@locale`...
const pluralForm = /^(?:zero|one|two|few|many|other|=\d+|@locale)$/;

function isPlural(value: Translations) {
    const forms = Object.entries(value);

    return forms.length > 0 && forms.every(([form, text]) => pluralForm.test(form) && typeof text === 'string');
}

function keys(translations: Translations, prefix = ''): string[] {
    return Object.entries(translations).flatMap(([key, value]) =>
        typeof value === 'string' || isPlural(value) ? [`${prefix}${key}`] : keys(value, `${prefix}${key}.`),
    );
}

// An empty group, such as a plural message `{}`, has no key to compare and would show nothing...
function emptyGroups(translations: Translations, prefix = ''): string[] {
    return Object.entries(translations).flatMap(([key, value]) => {
        if (typeof value === 'string') {
            return [];
        }

        return Object.keys(value).length === 0 ? [`${prefix}${key}`] : emptyGroups(value, `${prefix}${key}.`);
    });
}

function group(locale: string, name: string) {
    return files[`/lang/${locale}/${name}.json`] ?? {};
}

// What the packages look up in the application's translations themselves: laravel-rust-mcp-access the answers of its
// endpoint, laravel-rust-oauth the label of mcp-access's `WRITE` scope on its consent page, and every package its errors
// by the names in its `MESSAGES`. Their sources are crates', out of this
// test's sight; `tests/languages.rs` checks that every name of `MESSAGES` is here...
const lookedUpByPackages = [
    'mcp-access.not_found',
    'mcp-access.forbidden',
    'mcp-access.too_many_attempts',
    'mcp-access.try_again_in',
    'mcp-access.failed',
    'mcp-access.too_large',
    'mcp-access.tokens.write',
    'validation.mcp_access_areas_required',
    'validation.mcp_access_area_closed',
    'validation.mcp_access_write_closed',
    'validation.mcp_access_arguments_unreadable',
    'validation.permissions_undeclared',
    'validation.permissions_grant_exceeds_own',
    'validation.permissions_taking_exceeds_own',
    'validation.permissions_kept_for_self',
    'validation.permissions_name_taken',
    'validation.permissions_system_role_locked',
    'validation.permissions_invisible_characters',
    'validation.permissions_password_required',
    'validation.api_tokens_unauthenticated',
    'validation.api_tokens_token_in_url',
    'validation.api_tokens_several_tokens',
    'validation.api_tokens_missing_ability',
    'validation.api_tokens_too_many_tokens',
    'validation.api_tokens_unknown_ability',
    'validation.api_tokens_ability_not_grantable',
    'validation.api_tokens_lifetime_out_of_range',
    'validation.permissions_unknown_role',
    'validation.permissions_permissions_as_list',
    'validation.authentication_failed',
    'validation.authentication_throttled',
    'validation.authentication_throttled_one_second',
    'validation.authentication_confirmations_throttled',
    'validation.authentication_confirmations_throttled_one_second',
    'validation.authentication_requests_throttled',
    'validation.authentication_requests_throttled_one_second',
    'validation.authentication_invalid_link',
    'validation.authentication_invalid_first_password_link',
    'validation.authentication_invalid_magic_link',
    'validation.authentication_magic_link_other_browser',
    'validation.authentication_invalid_magic_code',
    'validation.authentication_magic_code_other_browser',
    'validation.authentication_wrong_password',
    'validation.authentication_confirm_first',
    'validation.authentication_not_confirmed',
    'validation.authentication_invisible_characters',
    'validation.authentication_common_password',
    'validation.authentication_context_password',
    'validation.authentication_breached_password',
    'validation.authentication_unchecked_password',
    'validation.authentication_wrong_code',
    'validation.authentication_code_required',
    'validation.authentication_two_factor_on',
    'validation.authentication_two_factor_not_pending',
    'validation.authentication_two_factor_off',
    'validation.authentication_two_factor_required',
    'validation.authentication_sign_in_again',
    'validation.authentication_set_up_two_factor',
    'validation.authentication_this_device',
    'validation.authentication_loosening_needs_sudo',
    'validation.authentication_off_while_managers_need_it',
    'validation.authentication_passkey_failed',
    'validation.authentication_passkey_expired',
    'validation.authentication_too_many_passkeys',
    'validation.authentication_invalid_passkey_name',
    'validation.authentication_last_passkey',
    'validation.authentication_passkeys_unavailable',
    'validation.oauth_client_name_invalid',
    'validation.oauth_redirect_uris_required',
    'validation.oauth_redirect_uri_invalid',
    'validation.oauth_scopes_required',
    'validation.oauth_too_many_grants',
];

// The `monitor` group is what laravel-rust-monitor looks up through `MonitorText`, its mails and the descriptions of its
// MCP tools; `tests/languages.rs` checks it against `MonitorText::KEYS` both ways...
const lookedUpByMonitor = (key: string) => key.startsWith('monitor.');

// The `audit` group is what laravel-rust-audit looks up through `AuditTerm`: actions, kinds, columns and its MCP tools,
// by keys built from their names; `tests/audit.rs` checks it against what the log watches and writes both ways.
const lookedUpByAudit = (key: string) => key.startsWith('audit.');

// Texts that only a build with the `passkeys` feature uses, or only one without: the app loads every file under
// `lang/`, whatever it was built with, so they stay in both builds. The code that uses them sits behind
// `#[cfg(feature = "passkeys")]` or its `not`; this list is where a reader learns which they are.
const onlyWithPasskeys = [
    'auth.passkeys.renamed',
    'mcp.tools.passkeys_list',
    'mcp.tools.passkeys_rename',
    'mcp.tools.security_status',
    'validation.authentication_passkey_failed',
    'validation.authentication_passkey_expired',
    'validation.authentication_too_many_passkeys',
    'validation.authentication_invalid_passkey_name',
    'validation.authentication_last_passkey',
];
const onlyWithoutPasskeys = ['mcp.tools.security_status_without_passkeys'];

const groups = [...new Set(Object.keys(files).map((path) => path.split('/')[3].replace('.json', '')))];

describe('translations', () => {
    it.each(groups)('has every text of %s in German and English', (name) => {
        expect(keys(group('de', name)).sort()).toEqual(keys(group('en', name)).sort());
    });

    it.each(groups)('has no empty group in %s', (name) => {
        expect(['de', 'en'].flatMap((locale) => emptyGroups(group(locale, name), `${locale}/${name}.`))).toEqual([]);
    });

    it('knows every key the server names', () => {
        const known = new Set([
            ...groups.flatMap((name) => keys(group('en', name), `${name}.`)),
            ...Object.keys(permissionsWording.en),
            ...Object.keys(mcpWording.en),
        ]);
        const named = server.flatMap(({ source }) => [
            ...[...source.matchAll(/"((?:app|auth|mail|mcp|validation|permissions)\.[a-z0-9_.]*[a-z0-9_])"/g)].map(
                (match) => match[1],
            ),
            ...[...source.matchAll(/permission!\("([^"]+)"\)/g)].map((match) => `permissions.${match[1]}`),
        ]);

        // A permission's own name, such as `mcp.use`, is no text...
        const permissions = server.flatMap(({ source }) =>
            [...source.matchAll(/(?:Permission::new|permission!)\("([^"]+)"/g)].map((match) => match[1]),
        );

        expect(named.length).toBeGreaterThan(0);
        expect(named.filter((key) => !known.has(key) && !permissions.includes(key))).toEqual([]);
    });

    it('names only texts it has as those of one build', () => {
        const known = new Set(groups.flatMap((name) => keys(group('en', name), `${name}.`)));

        expect([...onlyWithPasskeys, ...onlyWithoutPasskeys].filter((key) => !known.has(key))).toEqual([]);
    });

    it('uses every text it has', () => {
        const spelled = [...server, ...pages].flatMap(spelledKeys);
        const rust = server.filter(({ path }) => path.endsWith('.rs')).map(({ source }) => source);
        // What laravel-rust-localization looks up itself: `validation.attributes.<field>` for each field an input has,
        // and `validation.<name>` for each template of the app's own, listed in `validation_templates` as
        // `("<name>", ENGLISH)`...
        const templates = rust
            .flatMap((source) => [...source.matchAll(/fn validation_templates\(\)[^{]*\{([^}]*)\}/g)])
            .flatMap((block) => [...block[1].matchAll(/\("(\w+)", [A-Z_]+\)/g)])
            .map((match) => `validation.${match[1]}`);
        const field = (key: string) =>
            key.startsWith('validation.attributes.') &&
            rust.some((source) => new RegExp(`\\b${key.split('.')[2]}: [A-Z]`).test(source));
        const used = (key: string) =>
            spelled.some((pattern) => pattern.test(key)) ||
            templates.includes(key) ||
            field(key) ||
            lookedUpByPackages.includes(key) ||
            lookedUpByMonitor(key) ||
            lookedUpByAudit(key);

        const unused = groups.flatMap((name) => keys(group('en', name), `${name}.`)).filter((key) => !used(key));

        expect(spelled.length).toBeGreaterThan(0);
        expect(unused).toEqual([]);
    });
});

// A key as the code spells it. Only the server builds keys from parts, as in "mail.two_factor.{key}.subject" for
// format! or "mail.two_factor." ~ change ~ ".body" in a template; each part stands for one word, and
// `permission!("mcp.use")` labels its permission `permissions.mcp.use`. Pages name every key in full, so the type
// check sees it too.
function spelledKeys({ path, source }: { path: string; source: string }) {
    const part = '*';
    const joined = path.endsWith('.html') ? source.replace(/(["'])\s*~\s*\w+\s*~\s*\1/g, part) : source;
    const texts = [...joined.matchAll(/(["'`])((?:(?!\1).)*)\1/g)].map((match) =>
        path.endsWith('.rs') ? match[2].replace(/\{\w+\}/g, part) : match[2],
    );
    if (path.endsWith('.rs')) {
        texts.push(...[...source.matchAll(/permission!\("([^"]+)"\)/g)].map((match) => `permissions.${match[1]}`));
    }
    const allowed = path.endsWith('.ts') || path.endsWith('.tsx') ? '[\\w.]' : '[\\w.*]';
    const key = new RegExp(`^(?:app|auth|mail|mcp|validation|permissions)\\.${allowed}*$`);

    return texts
        .filter((text) => key.test(text))
        .map((text) => new RegExp(`^${text.replaceAll('.', '\\.').replaceAll(part, '[a-z0-9_]+')}$`));
}
