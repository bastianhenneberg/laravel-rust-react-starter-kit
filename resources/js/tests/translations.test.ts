import { type Message } from '@/lib/choose';
import { globSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vite-plus/test';

type Texts = Record<string, Message>;

// What the pages get, `lang/<locale>.json`, and what only the server says, `lang-server/<set>/<locale>.json`. The
// English text is the key: `de.json` has every text, `en.json` only what English says otherwise than the key.
const files = import.meta.glob<Texts>(['/lang/*.json', '/lang-server/*/*.json'], { eager: true, import: 'default' });

const folders = [...new Set(Object.keys(files).map((path) => path.slice(1, path.lastIndexOf('/'))))];

function texts(folder: string, locale = 'de') {
    return Object.keys(files[`/${folder}/${locale}.json`] ?? {});
}

// Read from disk, not through import.meta.glob, which knip would count as importing every file it names. The
// tests are left out: they must not keep a text alive.
function read(patterns: string[]) {
    return globSync(patterns)
        .filter((path) => !path.split('/').includes('tests'))
        .map((path) => readFileSync(path, 'utf8'));
}

// The name of a feature a text depends on is none itself.
const rust = read(['src/**/*.rs']).map((source) => source.replace(/cfg!\([^)]*\)/g, ''));
const templates = read(['resources/views/**/*.html']);
const pages = read(['resources/js/**/*.{ts,tsx}']);

// What laravel-rust-mcp-access says through the application's translations: the answers of the endpoint, which
// `tests/languages.rs` checks against `Notice::ALL`, and the label of its `WRITE` ability on the consent page, whose
// German that test asks for as well: this list only keeps the texts from counting as unused.
const saidByPackages = [
    'Not found.',
    'You may not do that.',
    "That can't be done.",
    'Too many attempts. Try again in a moment.',
    'Something went wrong.',
    'Others changed the same data at the same time. Nothing was changed; try again.',
    'That took too long. Try again.',
    'The answer is larger than 1 MiB. Ask for less, such as with a filter or a smaller page.',
    'This tool changes data, and the token may only read: sign in again and allow mcp:write.',
    'Change things through MCP',
];

// What the app says in the words of laravel-rust-authentication and laravel-rust-permissions, which bring the German.
const wordedByPackages = [
    'Confirm your password first.',
    'The password is incorrect.',
    'The selected role does not exist.',
];

// The pages' own texts of a package are looked up by a name, not by their English, and the app words these anew: here
// unlinking an account and a new password end tokens and agents, too, which laravel-rust-authentication doesn't know of.
const rewordedForPages = [
    'authentication.identities.description',
    'authentication.password.description',
    'authentication.password.description_none',
];

// The words laravel-rust-audit builds from the names of actions, records and columns, such as `Is super admin`.
// `tests/audit.rs` checks them against what the log watches and writes, both ways.
const AUDIT = 'lang-server/audit';

// How Rust spells a string: `\` at the end of a line continues it without the break and the indentation.
const rustString = /"((?:[^"\\]|\\[^])*)"/g;

function spelledInRust(source: string) {
    return [...source.replaceAll("'\"'", '').matchAll(rustString)].map((match) =>
        match[1].replace(/\\\n\s*/g, '').replaceAll('\\"', '"'),
    );
}

function spelledInPages(source: string) {
    return [...source.matchAll(/(["'`])((?:(?!\1)[^\\\n]|\\.)*)\1/g)].map((match) => match[2]);
}

/** What stands within the parentheses of every call that `call` finds, up to and with the opening one. */
function argumentsOf(source: string, call: RegExp) {
    return [...source.matchAll(call)].map((match) => {
        const start = match.index + match[0].length;
        let open = 1;
        const end = [...source.slice(start).matchAll(/"(?:[^"\\]|\\[^])*"|[()]/g)].find(([found]) => {
            open += found === '(' ? 1 : found === ')' ? -1 : 0;

            return open === 0;
        });

        return source.slice(start, start + (end?.index ?? 0));
    });
}

/** The strings within the parentheses of every call that `call` finds. */
function spelledWithin(source: string, call: RegExp) {
    return argumentsOf(source, call).flatMap(spelledInRust);
}

// The calls that say a text, and the macro that spells one to be said elsewhere: menu titles, toasts, the labels of
// permissions, MCP areas and a tenant's settings, and whatever else is a `Text` come from nowhere else. That the labels
// have their German in lang/, `tests/languages.rs` checks, those the packages bring among them.
const says = /(?:lang::get!|\b__)\(/g;
const saysByNumber = /lang::choice!\(/g;
const spells = /\btext!\(/g;

// What `lang::get!` says without spelling it, each in one place, next to a `Text` by its `english()`: texts of the
// packages, and what `text()` in `src/testing.rs` is asked for. `tests/audit.rs` checks the audit log's values, `text`.
const saidFromElsewhere = ['AREA_CLOSED', 'ARGUMENTS_UNREADABLE', 'HOLDER_CHANGED', 'key', 'text'];

describe('translations', () => {
    it.each(folders)('has every text of %s in German', (folder) => {
        expect(texts(folder).length).toBeGreaterThan(0);
        expect(texts(folder, 'en').filter((key) => !texts(folder).includes(key))).toEqual([]);
    });

    it.each(Object.keys(files))('has no empty text in %s', (path) => {
        const empty = Object.entries(files[path]).filter(
            ([, text]) => text === '' || (typeof text !== 'string' && Object.keys(text).length === 0),
        );

        expect(empty).toEqual([]);
    });

    it('looks every text up by its English', () => {
        const byName = (locale: string) =>
            folders.flatMap((folder) => texts(folder, locale)).filter((key) => /^[a-z-]+(?:\.[a-z_]+)+$/.test(key));

        expect(byName('de')).toEqual(rewordedForPages);
        expect(byName('en')).toEqual(rewordedForPages);
    });

    // The server reads all of them as one: a text in two places could differ between them, and only one would show.
    it('has each text in one place', () => {
        const all = folders.flatMap((folder) => texts(folder));

        expect(all.filter((key, at) => all.indexOf(key) !== at)).toEqual([]);
    });

    // Groups, `lang/<locale>/<group>.json`, are what laravel-rust-localization stops reading in 1.0 and warns about at
    // every start.
    it('has no groups of texts left', () => {
        expect(globSync('lang/*/**/*.json')).toEqual([]);
    });

    // Every page brings all of lang/, a guest's too: what no page shows would only tell a visitor of the app's inside.
    it('keeps what only the server says out of lang/', () => {
        const onPages = new Set(pages.flatMap(spelledInPages));
        const count = (strings: string[], key: string) => strings.filter((text) => text === key).length;
        const spelled = [...rust.flatMap(spelledInRust), ...templates.flatMap(spelledInRust)];
        const said = [...rust, ...templates].flatMap((source) => spelledWithin(source, says));

        const onlySaid = texts('lang').filter(
            (key) => !onPages.has(key) && count(said, key) > 0 && count(said, key) === count(spelled, key),
        );

        expect(onlySaid).toEqual([]);
    });

    it('knows every text the server names', () => {
        const known = new Set([...folders.flatMap((folder) => texts(folder)), ...wordedByPackages]);
        const named = [
            ...[...rust, ...templates].flatMap((source) => spelledWithin(source, says)),
            // The English singular is no key, the plural is.
            ...rust.flatMap((source) => spelledWithin(source, saysByNumber).filter((_, at) => at % 2 === 1)),
            ...rust.flatMap((source) => spelledWithin(source, spells)),
        ];

        expect(named.length).toBeGreaterThan(0);
        expect(named.filter((text) => !known.has(text))).toEqual([]);
    });

    // A text handed on as a plain string would slip past the test above.
    it('says no text it does not see spelled', () => {
        const said = rust
            .flatMap((source) => argumentsOf(source, /lang::get!\(/g))
            .filter((text) => !text.includes('"') && !/^&?[$\w.()]+\.english\(\)/.test(text));

        expect(said.toSorted()).toEqual(saidFromElsewhere);
        expect(rust.filter((source) => source.includes('Text::spelled('))).toEqual([]);
    });

    it('uses every text it has', () => {
        const spelled = new Set([
            ...rust.flatMap(spelledInRust),
            ...templates.flatMap(spelledInRust),
            ...pages.flatMap(spelledInPages),
            ...saidByPackages,
            ...rewordedForPages,
        ]);
        // The name of a field in validation messages: `first name` for `first_name`.
        const fields = new Set(rust.flatMap((source) => source.match(/\b[a-z][a-z0-9_]*(?=:)/g) ?? []));
        const isUsed = (key: string) => spelled.has(key) || fields.has(key.replaceAll(' ', '_'));

        const unused = folders
            .filter((folder) => folder !== AUDIT)
            .flatMap((folder) => texts(folder))
            .filter((key) => !isUsed(key));

        expect(unused).toEqual([]);
    });
});
