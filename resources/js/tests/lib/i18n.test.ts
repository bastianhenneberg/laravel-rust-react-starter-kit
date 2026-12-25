import { choose } from '@/lib/choose';
import { fill, lookUp, translate } from '@/lib/i18n';
import { describe, expect, it } from 'vite-plus/test';

const translations = {
    ':count codes for :name': { one: ':count Code für :name', other: ':count Codes für :name' },
    ':count files': { '@locale': 'en', one: ':count file', other: ':count files' },
    ':count codes': { '=0': 'No codes', one: ':count code', other: ':count codes' },
    Save: 'Speichern',
};

/** As the data table reads its plural messages: the form for `count`, its placeholders filled. */
function plural(key: string, locale: string, count: number, replace: Record<string, string> = {}) {
    const found = lookUp(translations, key);

    return found === undefined ? key : fill(choose(found, count, locale), { count, ...replace });
}

describe('plural messages', () => {
    it('chooses the form by the number and fills :count and the rest', () => {
        expect(plural(':count codes for :name', 'en', 1, { name: 'Ada' })).toBe('1 Code für Ada');
        expect(plural(':count codes for :name', 'de', 2, { name: 'Ada' })).toBe('2 Codes für Ada');
    });

    it('takes an exact number before the form', () => {
        expect(plural(':count codes', 'en', 0)).toBe('No codes');
        expect(plural(':count codes', 'en', 1)).toBe('1 code');
    });

    it('chooses a message from a fallback by the rules of its own language', () => {
        // French counts 0 as one, English as other: an English text on a French page is still counted the English way.
        expect(plural(':count files', 'fr', 0)).toBe('0 files');
        expect(plural(':count codes for :name', 'fr', 0, { name: 'Ada' })).toBe('0 Code für Ada');
    });

    it('finds a text by its whole key only', () => {
        expect(lookUp(translations, 'Save')).toBe('Speichern');
        expect(lookUp(translations, 'Sav')).toBeUndefined();
        expect(plural(':count more', 'en', 3)).toBe(':count more');
    });
});

describe("the packages' toasts", () => {
    it('take only their own texts, nothing an object inherits', () => {
        expect(translate({}, 'en', 'toString')).toBe('toString');
        expect(translate({}, 'constructor', 'permissions.roles.saved')).toBe('Role saved.');
        expect(translate({}, 'de', 'permissions.roles.saved')).toBe('Rolle gespeichert.');
    });
});
