import { useTranslation } from '@/vendor/multi-tenant/i18n';
import { usePage } from '@inertiajs/react';
import { renderHook } from '@testing-library/react';
import { describe, expect, it, vi } from 'vite-plus/test';

type Translations = { [key: string]: string | Translations };

function translation(locale: string, translations: Translations = {}) {
    vi.mocked(usePage).mockReturnValue({ props: { locale, translations } } as unknown as ReturnType<typeof usePage>);

    return renderHook(() => useTranslation()).result.current;
}

// The console's texts are looked up by name in plain objects: a language or a placeholder named as one of
// `Object.prototype`'s members must not find that member.
describe("the tenants' console wording", () => {
    it('speaks German and English', () => {
        expect(translation('de').t('tenants.title')).toBe('Mandanten');
        expect(translation('en').t('tenants.title')).toBe('Tenants');
    });

    it('falls back to English for a language named as a member of every object', () => {
        for (const locale of ['constructor', '__proto__', 'toString', 'hasOwnProperty']) {
            expect(translation(locale).t('tenants.title')).toBe('Tenants');
        }
    });

    it('leaves a placeholder named as a member of every object as it is', () => {
        const { t } = translation('en', { tenants: { title: 'Tenants of :constructor and :toString' } });

        expect(t('tenants.title')).toBe('Tenants of :constructor and :toString');
        expect(t('tenants.title', { constructor: 'Acme' })).toBe('Tenants of Acme and :toString');
    });
});
