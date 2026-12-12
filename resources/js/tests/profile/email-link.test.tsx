import { locales, setPage, text } from '@/tests/page';
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vite-plus/test';

import ConfirmEmail from '@/pages/profile/ConfirmEmail';
import EmailLinkInvalid from '@/pages/profile/EmailLinkInvalid';

afterEach(cleanup);

describe.each(locales)('pages of the link in the address mail (%s)', (locale) => {
    const t = (key: string, replace?: Record<string, number>) => text(locale, `app.email_change.${key}`, replace);
    const headings = () => screen.getAllByRole('heading').map((heading) => heading.textContent);

    it('names the confirmation once, with the new address in its own section', () => {
        setPage(locale);
        render(<ConfirmEmail email="new@example.com" action="/profile/email/confirm?signature=x" />);

        expect(headings()).toEqual([t('confirm_title'), t('confirm_email')]);
        expect(screen.getByLabelText(text(locale, 'auth.login.email'))).toHaveProperty('value', 'new@example.com');
        expect(screen.getByRole('button', { name: t('confirm_submit') })).toBeDefined();
    });

    it('says once that the link is invalid, with the way back beside it', () => {
        setPage(locale);
        render(<EmailLinkInvalid minutes={30} />);

        expect(headings()).toEqual([t('invalid_title')]);
        expect(screen.getByText(t('invalid_description', { minutes: 30 }))).toBeDefined();
        expect(screen.getByRole('link', { name: t('back') })).toBeDefined();
    });
});
