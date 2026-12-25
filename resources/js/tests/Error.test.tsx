import { locales, setPage, text } from '@/tests/page';
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import ErrorPage from '@/pages/Error';

describe.each(locales)('Error (%s)', (locale) => {
    it('says what went wrong and leads back to the start page', () => {
        setPage(locale);
        render(<ErrorPage error={{ status: 404, message: 'Not Found' }} />);

        expect(screen.getByText(text(locale, "This page doesn't exist."))).toBeTruthy();
        expect(screen.getByRole('link', { name: text(locale, 'Go to the start page') }).getAttribute('href')).toBe('/');
    });
});
