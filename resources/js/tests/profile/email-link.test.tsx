import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vite-plus/test';

import ConfirmEmail from '@/pages/profile/ConfirmEmail';
import EmailLinkInvalid from '@/pages/profile/EmailLinkInvalid';

afterEach(cleanup);

describe.each(locales)('pages of the link in the address mail (%s)', (locale) => {
    const t = (key: TranslationKey, replace?: Record<string, number>) => text(locale, key, replace);
    const headings = () => screen.getAllByRole('heading').map((heading) => heading.textContent);

    it('names the confirmation once, with the new address in its own section', () => {
        setPage(locale);
        render(<ConfirmEmail email="new@example.com" action="/profile/email/confirm?signature=x" />);

        expect(headings()).toEqual([t('Confirm new address'), t('New address')]);
        expect(screen.getByLabelText(text(locale, 'Email address'))).toHaveProperty('value', 'new@example.com');
        expect(screen.getByRole('button', { name: t('Confirm address') })).toBeDefined();
    });

    it('says once that the link is invalid, with the way back beside it', () => {
        setPage(locale);
        render(<EmailLinkInvalid minutes={30} />);

        expect(headings()).toEqual([t('Invalid link')]);
        expect(
            screen.getByText(
                t(
                    'This link has expired, was changed, belongs to another account, or the change is already done or discarded. A link works for :minutes minutes; you can send a new one from your profile.',
                    { minutes: 30 },
                ),
            ),
        ).toBeDefined();
        expect(screen.getByRole('link', { name: t('Back to profile') })).toBeDefined();
    });
});
