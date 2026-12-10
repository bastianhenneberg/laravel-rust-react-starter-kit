import AppLayout from '@/layouts/app-layout';
import { render, screen } from '@testing-library/react';
import { expect, it } from 'vite-plus/test';

import { locales, setPage } from '../page';

// Each menu entry of the sidebar carries a tooltip for when the sidebar is folded to its icons, and a tooltip
// without its provider throws, taking the whole page down with it.
it.each(locales)('shows the menu with its tooltips, folded or not (%s)', (locale) => {
    for (const sidebar_open of [true, false]) {
        setPage(locale, {
            auth: { user: { name: 'Ada', email: 'ada@example.com', avatar: null } },
            navigation: [{ title: 'Dashboard', href: '/dashboard', icon: 'layout-grid' }],
            administration: null,
            sidebar_open,
            module_links: [],
        });
        const { unmount } = render(
            <AppLayout>
                <p>Inhalt</p>
            </AppLayout>,
        );

        expect(screen.getByRole('link', { name: 'Dashboard' }).getAttribute('href')).toBe('/dashboard');
        unmount();
    }
});
