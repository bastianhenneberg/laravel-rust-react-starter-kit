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

// Keys that are no English text: `mcp-access.tokens.write` is fixed by laravel-rust-mcp-access, the label of its `WRITE`
// ability on the consent page; the others are texts German says two ways, so the English alone doesn't tell which.
const keysByName = ['mcp-access.tokens.write', 'app.current_password.wrong', 'app.mail_setup.section'];

// What laravel-rust-mcp-access says through the application's translations: the answers of the endpoint, which
// `tests/languages.rs` checks against `Notice::ALL`, and the label above.
const saidByPackages = [
    'Not found.',
    'You may not do that.',
    "That can't be done.",
    'Too many attempts. Try again in a moment.',
    'Something went wrong.',
    'Others changed the same data at the same time. Nothing was changed; try again.',
    'The answer is larger than 1 MiB. Ask for less, such as with a filter or a smaller page.',
    'This tool changes data, and the token may only read: sign in again and allow mcp:write.',
    'mcp-access.tokens.write',
];

// What the app says in the words of laravel-rust-authentication and laravel-rust-permissions, which bring the German.
const wordedByPackages = ['Confirm your password first.', 'The selected role does not exist.'];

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

/** The strings within the parentheses of every call that `call` finds, up to and with the opening one. */
function spelledWithin(source: string, call: RegExp) {
    return [...source.matchAll(call)].flatMap((match) => {
        const start = match.index + match[0].length;
        const strings = [...source.slice(start).matchAll(/"(?:[^"\\]|\\[^])*"|[()]/g)];
        let open = 1;
        const end = strings.findIndex(([found]) => {
            open += found === '(' ? 1 : found === ')' ? -1 : 0;

            return open === 0;
        });

        return strings.slice(0, end).flatMap(([found]) => spelledInRust(found));
    });
}

// The calls that say a text, or hand it to a page that does.
const says = /(?:lang::get!|\b__)\(/g;
const saysByNumber = /lang::choice!\(/g;
const handsToAPage = /(?:Toast::\w+|NavItem::new|Permission(?:Group)?::new|Ability::new|TenantSetting::\w+)\(/g;

// Names among what is handed to a page, such as `users`, `mcp.use` or `service_accounts`, are no texts.
const isName = (text: string) => /^[a-z0-9_.-]*$/.test(text);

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

    // A key by name shows on the page as it is where a file lacks it, so English needs it too.
    it('names a text by a key of its own only where the English is not enough', () => {
        const byName = folders.flatMap((folder) => texts(folder)).filter((key) => /^[a-z-]+(?:\.[a-z_]+)+$/.test(key));

        expect(byName.sort()).toEqual([...keysByName].sort());
        expect(
            keysByName.filter((key) => !texts('lang', 'en').concat(texts('lang-server/app', 'en')).includes(key)),
        ).toEqual([]);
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
            ...rust.flatMap((source) => spelledWithin(source, handsToAPage)).filter((text) => !isName(text)),
        ];

        expect(named.length).toBeGreaterThan(0);
        expect(named.filter((text) => !known.has(text))).toEqual([]);
    });

    it('uses every text it has', () => {
        const spelled = new Set([
            ...rust.flatMap(spelledInRust),
            ...templates.flatMap(spelledInRust),
            ...pages.flatMap(spelledInPages),
            ...saidByPackages,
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
