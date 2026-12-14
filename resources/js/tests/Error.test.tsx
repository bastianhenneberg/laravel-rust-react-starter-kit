import { locales, setPage, text } from '@/tests/page';
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import ErrorPage from '@/pages/Error';

describe.each(locales)('Error (%s)', (locale) => {
    it('says what went wrong and leads back to the start page', () => {
        setPage(locale);
        render(<ErrorPage error={{ status: 404, message: 'Not Found' }} />);

        expect(screen.getByText(text(locale, 'app.errors.404'))).toBeTruthy();
        expect(screen.getByRole('link', { name: text(locale, 'app.errors.home') }).getAttribute('href')).toBe('/');
    });
});
