import { type Message } from '@/lib/choose';
import { messages as mcpWording } from '@/vendor/mcp-access/i18n';
import { messages as permissionsWording } from '@/vendor/permissions/i18n';
import { globSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vite-plus/test';

type Texts = Record<string, Message>;

// What the pages get, `lang/<locale>.json`, and what only the server says, `lang-server/<set>/<locale>.json`. The
// pages' keys are checked by the type check; these are the texts it can't see.
const files = import.meta.glob<Texts>(['/lang/*.json', '/lang-server/*/*.json'], { eager: true, import: 'default' });

// Read from disk, not through import.meta.glob, which knip would count as importing every file it names. The
// tests are left out: they must not keep a text alive.
function read(patterns: string[]) {
    return globSync(patterns)
        .filter((path) => !path.split('/').includes('tests'))
        .map((path) => ({ path, source: readFileSync(path, 'utf8') }));
}

const server = read(['src/**/*.rs', 'resources/views/**/*.html']);
const pages = read(['resources/js/**/*.{ts,tsx}']);

// The app's own keys. `lang/<locale>.json` also holds the names of fields in validation messages, by their English
// text, and any text of a package the app words its own way, in the languages it wants to.
const ownKey = /^(?:app|auth|audit|mail|mcp|mcp-access|permissions|validation)\./;

const folders = [...new Set(Object.keys(files).map((path) => path.slice(1, path.lastIndexOf('/'))))];

function keys(folder: string, locale = 'en') {
    return Object.keys(files[`/${folder}/${locale}.json`] ?? {}).filter((key) => ownKey.test(key));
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

describe('translations', () => {
    it.each(folders)('has every text of %s in German and English', (folder) => {
        expect(keys(folder, 'en').length).toBeGreaterThan(0);
        expect(keys(folder, 'de').sort()).toEqual(keys(folder, 'en').sort());
    });

    it.each(Object.keys(files))('has no empty text in %s', (path) => {
        const empty = Object.entries(files[path]).filter(
            ([, text]) => text === '' || (typeof text !== 'string' && Object.keys(text).length === 0),
        );

        expect(empty).toEqual([]);
    });

    // Groups, `lang/<locale>/<group>.json`, are what laravel-rust-localization stops reading in 1.0 and warns about at
    // every start.
    it('has no groups of texts left', () => {
        expect(globSync('lang/*/**/*.json')).toEqual([]);
    });

    // Every page brings all of lang/, a guest's too: what no page shows would only tell a visitor of the app's inside.
    it('keeps what only the server says out of lang/', () => {
        const shared = keys('lang');

        expect(shared.filter((key) => /^(?:audit|mail|mcp|validation|app\.console)\./.test(key))).toEqual([]);
    });

    it('knows every key the server names', () => {
        const known = new Set([
            ...folders.flatMap((folder) => keys(folder)),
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

        const unused = folders.flatMap((folder) => keys(folder)).filter((key) => !used(key));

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
