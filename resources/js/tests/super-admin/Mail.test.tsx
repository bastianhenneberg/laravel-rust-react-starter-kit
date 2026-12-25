import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import Mail from '@/pages/super-admin/Mail';
import { type PageProps } from '@/wayfinder/pages';

const setup = (state: PageProps<'super-admin/Mail'>['mail']['state']): PageProps<'super-admin/Mail'> => ({
    mail: { state, mailer: 'smtp', from: 'hello@example.com' },
    test_mail: '/super-admin/test-mail',
});

describe.each(locales)('super-admin/Mail (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

    it('says what stays off only until a test email went out', () => {
        setPage(locale);
        const { rerender } = render(<Mail {...setup({ status: 'untested' })} />);
        expect(
            screen.getByText(
                t(
                    'A test email to you shows whether sending works. Until then, resetting a password and registering stay off, and no account can be switched on.',
                ),
            ),
        ).toBeTruthy();

        rerender(<Mail {...setup({ status: 'working', tested_at: '2026-12-14T09:00:00Z' })} />);
        expect(screen.getByText(t('A test email to you shows whether sending works.'))).toBeTruthy();
        expect(
            screen.queryByText(
                t(
                    'A test email to you shows whether sending works. Until then, resetting a password and registering stay off, and no account can be switched on.',
                ),
            ),
        ).toBeNull();
    });
});
