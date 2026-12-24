import { choose } from '@/lib/choose';
import { fill, lookUp, translate } from '@/lib/i18n';
import { describe, expect, it } from 'vite-plus/test';

const translations = {
    'app.codes': { one: ':count code for :name', other: ':count codes for :name' },
    'app.fallback': { '@locale': 'en', one: ':count file', other: ':count files' },
    'app.none': { '=0': 'No codes', one: ':count code', other: ':count codes' },
    'app.nested.text': 'A text',
};

/** As the data table reads its plural messages: the form for `count`, its placeholders filled. */
function plural(key: string, locale: string, count: number, replace: Record<string, string> = {}) {
    const found = lookUp(translations, key);

    return found === undefined ? key : fill(choose(found, count, locale), { count, ...replace });
}

describe('plural messages', () => {
    it('chooses the form by the number and fills :count and the rest', () => {
        expect(plural('app.codes', 'en', 1, { name: 'Ada' })).toBe('1 code for Ada');
        expect(plural('app.codes', 'de', 2, { name: 'Ada' })).toBe('2 codes for Ada');
    });

    it('takes an exact number before the form', () => {
        expect(plural('app.none', 'en', 0)).toBe('No codes');
        expect(plural('app.none', 'en', 1)).toBe('1 code');
    });

    it('chooses a message from a fallback by the rules of its own language', () => {
        // French counts 0 as one, English as other: an English text on a French page is still counted the English way.
        expect(plural('app.fallback', 'fr', 0)).toBe('0 files');
        expect(plural('app.codes', 'fr', 0, { name: 'Ada' })).toBe('0 code for Ada');
    });

    it('finds a text by its whole key only', () => {
        expect(lookUp(translations, 'app.nested.text')).toBe('A text');
        expect(lookUp(translations, 'app.nested')).toBeUndefined();
        expect(plural('app.missing', 'en', 3)).toBe('app.missing');
    });
});

describe("the packages' toasts", () => {
    it('take only their own texts, nothing an object inherits', () => {
        expect(translate({}, 'en', 'toString')).toBe('toString');
        expect(translate({}, 'constructor', 'permissions.roles.saved')).toBe('Role saved.');
        expect(translate({}, 'de', 'permissions.roles.saved')).toBe('Rolle gespeichert.');
    });
});
