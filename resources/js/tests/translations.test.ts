import { messages as mcpWording } from '@/vendor/mcp-access/i18n';
import { messages as permissionsWording } from '@/vendor/permissions/i18n';
import { globSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vite-plus/test';

type Group = { [key: string]: string | Group };

// The pages' keys are checked by the type check; these are the texts it can't see.
const files = import.meta.glob<Group>(['/lang/*/*.json', '/lang/*/*/*.json', '/lang-server/*/*.json'], {
    eager: true,
    import: 'default',
});

// Read from disk, not through import.meta.glob, which knip would count as importing every file it names. The
// tests are left out: they must not keep a text alive.
function read(patterns: string[]) {
    return globSync(patterns)
        .filter((path) => !path.split('/').includes('tests'))
        .map((path) => ({ path, source: readFileSync(path, 'utf8') }));
}

const server = read(['src/**/*.rs', 'resources/views/**/*.html']);
const pages = read(['resources/js/**/*.{ts,tsx}']);

// A plural message is one key, whose forms differ between languages: German has `one` and `other`, Polish also
// `few` and `many`. A message from a fallback language names it under `@locale`.
const pluralForm = /^(?:zero|one|two|few|many|other|=\d+|@locale)$/;

function isPlural(value: Group) {
    const forms = Object.entries(value);

    return forms.length > 0 && forms.every(([form, text]) => pluralForm.test(form) && typeof text === 'string');
}

function keys(translations: Group, prefix = ''): string[] {
    return Object.entries(translations).flatMap(([key, value]) =>
        typeof value === 'string' || isPlural(value) ? [`${prefix}${key}`] : keys(value, `${prefix}${key}.`),
    );
}

// An empty group, such as a plural message `{}`, has no key to compare and would show nothing.
function emptyGroups(translations: Group, prefix = ''): string[] {
    return Object.entries(translations).flatMap(([key, value]) => {
        if (typeof value === 'string') {
            return [];
        }

        return Object.keys(value).length === 0 ? [`${prefix}${key}`] : emptyGroups(value, `${prefix}${key}.`);
    });
}

// A file's name below its language: `app` for `lang/en/app.json`, and `passkeys/auth` for the group `auth` of the text
// set `passkeys`, `lang/en/passkeys/auth.json`, whose keys start with `auth.` as the group's own do. What only the
// server says is `lang-server/mcp` for `lang-server/mcp/en.json`, which holds whole keys.
function group(locale: string, name: string) {
    return files[`/lang/${locale}/${name}.json`] ?? files[`/${name}/${locale}.json`] ?? {};
}

function prefix(name: string) {
    return name.startsWith('lang-server/') ? '' : `${name.split('/').at(-1)}.`;
}

// What laravel-rust-mcp-access looks up in the application's translations itself, the answers of its endpoint, and
// laravel-rust-oauth, the label of mcp-access's `WRITE` scope on its consent page. Their sources are crates', out of
// this test's sight; `tests/languages.rs` checks the endpoint's answers against `Notice::ALL`.
const lookedUpByPackages = [
    'mcp-access.not_found',
    'mcp-access.forbidden',
    'mcp-access.refused',
    'mcp-access.too_many_attempts',
    'mcp-access.try_again_in',
    'mcp-access.failed',
    'mcp-access.conflict',
    'mcp-access.too_large',
    'mcp-access.needs_write',
    'mcp-access.tokens.write',
];

// The `audit` group is what laravel-rust-audit looks up through `AuditTerm`: actions, kinds, columns and its MCP tools,
// by keys built from their names; `tests/audit.rs` checks it against what the log watches and writes both ways.
const lookedUpByAudit = (key: string) => key.startsWith('audit.');

const groups = [
    ...new Set(
        Object.keys(files).map((path) =>
            path.startsWith('/lang-server/')
                ? path.split('/').slice(1, -1).join('/')
                : path.split('/').slice(3).join('/').replace('.json', ''),
        ),
    ),
];

describe('translations', () => {
    it.each(groups)('has every text of %s in German and English', (name) => {
        expect(keys(group('de', name)).sort()).toEqual(keys(group('en', name)).sort());
    });

    it.each(groups)('has no empty group in %s', (name) => {
        expect(['de', 'en'].flatMap((locale) => emptyGroups(group(locale, name), `${locale}/${name}.`))).toEqual([]);
    });

    // Every page brings all of lang/, a guest's too: what no page shows would only tell a visitor of the app's inside.
    it('keeps what only the server says out of lang/', () => {
        const shared = groups
            .filter((name) => !name.startsWith('lang-server/'))
            .flatMap((name) => keys(group('en', name), prefix(name)));

        expect(shared.length).toBeGreaterThan(0);
        expect(shared.filter((key) => /^(?:audit|mail|mcp|validation|app\.console)\./.test(key))).toEqual([]);
    });

    it('knows every key the server names', () => {
        const known = new Set([
            ...groups.flatMap((name) => keys(group('en', name), prefix(name))),
            ...Object.keys(permissionsWording.en),
            ...Object.keys(mcpWording.en),
        ]);
        const named = server.flatMap(({ source }) => [
            ...[...source.matchAll(/"((?:app|auth|mail|mcp|validation|permissions)\.[a-z0-9_.]*[a-z0-9_])"/g)].map(
                (match) => match[1],
            ),
            ...[...source.matchAll(/permission!\("([^"]+)"\)/g)].map((match) => `permissions.${match[1]}`),
        ]);

        // A permission's own name, such as `mcp.use`, is no text, so it needs no translation.
        const permissions = server.flatMap(({ source }) =>
            [...source.matchAll(/(?:Permission::new|permission!)\("([^"]+)"/g)].map((match) => match[1]),
        );

        expect(named.length).toBeGreaterThan(0);
        expect(named.filter((key) => !known.has(key) && !permissions.includes(key))).toEqual([]);
    });

    it('uses every text it has', () => {
        const spelled = [...server, ...pages].flatMap(spelledKeys);
        const used = (key: string) =>
            spelled.some((pattern) => pattern.test(key)) || lookedUpByPackages.includes(key) || lookedUpByAudit(key);

        const unused = groups.flatMap((name) => keys(group('en', name), prefix(name))).filter((key) => !used(key));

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
