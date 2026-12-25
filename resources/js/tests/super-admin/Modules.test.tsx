import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import Modules from '@/pages/super-admin/Modules';
import { type ListedModule, type Monitoring, type Switched } from '@/wayfinder/pages';

const put = vi.spyOn(router, 'put');
const modules: ListedModule[] = [
    { name: 'notes', title: 'Notes', icon: 'notebook-pen', enabled: true, href: '/super-admin/modules/notes' },
];
const monitoring: Monitoring = {
    recording: true,
    href: '/super-admin/monitoring',
    monitor: '/super-admin/monitor',
};

describe.each(locales)('super-admin/Modules (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

    function renderPage(devtools: Switched | null, recording = true) {
        setPage(locale);
        render(
            <Modules
                modules={modules}
                devtools={devtools}
                monitoring={{ ...monitoring, recording, monitor: recording ? monitoring.monitor : null }}
            />,
        );

        return userEvent.setup();
    }

    it('shows the developer tools for super admins with their switch', async () => {
        const user = renderPage({ shown: false, href: '/super-admin/devtools' });
        expect(screen.getByRole('region', { name: t('Developer tools') })).toBeTruthy();
        expect(
            screen.getByText(
                t(
                    "Switches the developer tools of this installation on and off. On, you, and only super admins, see their toolbar on every page, without a key; off, they are gone for everyone, on the application's machine too. Only developer builds with APP_ENV=local have them, never production.",
                ),
            ),
        ).toBeTruthy();
        const toggle = screen.getByRole('switch', { name: t('Tools available') });
        expect(toggle.getAttribute('aria-checked')).toBe('false');

        await user.click(toggle);

        expect(put).toHaveBeenCalledWith('/super-admin/devtools', { shown: true }, expect.anything());
    });

    it('has no switch in a build without the developer tools', () => {
        renderPage(null);

        expect(screen.queryByRole('region', { name: t('Developer tools') })).toBeNull();
        expect(screen.getAllByRole('switch')).toHaveLength(2);
    });

    it('switches the monitor off and links to it', async () => {
        const m = (key: TranslationKey) => text(locale, key);
        const user = renderPage(null);
        expect(screen.getByRole('region', { name: m('Monitor') })).toBeTruthy();
        expect(screen.getByRole('link', { name: m('Open the monitor') }).getAttribute('href')).toBe(
            '/super-admin/monitor',
        );
        const toggle = screen.getByRole('switch', { name: m('Record') });
        expect(toggle.getAttribute('aria-checked')).toBe('true');

        await user.click(toggle);

        expect(put).toHaveBeenCalledWith('/super-admin/monitoring', { recording: false }, expect.anything());
    });

    it('links to the monitor only while it records, as its pages are gone otherwise', () => {
        const m = (key: TranslationKey) => text(locale, key);
        renderPage(null, false);

        expect(screen.getByRole('switch', { name: m('Record') }).getAttribute('aria-checked')).toBe('false');
        expect(screen.queryByRole('link', { name: m('Open the monitor') })).toBeNull();
    });

    it('has no monitor in a build without it', () => {
        const m = (key: TranslationKey) => text(locale, key);
        setPage(locale);
        render(<Modules modules={modules} devtools={null} />);

        expect(screen.queryByRole('region', { name: m('Monitor') })).toBeNull();
        expect(screen.getAllByRole('switch')).toHaveLength(1);
    });

    it('says the state of every switch in a word right beside it', () => {
        const state = (key: TranslationKey) => text(locale, key);
        const m = (key: TranslationKey) => text(locale, key);
        const wordBeside = (toggle: HTMLElement) => toggle.parentElement?.textContent;

        renderPage({ shown: false, href: '/super-admin/devtools' }, true);
        const devtools = screen.getByRole('switch', { name: t('Tools available') });
        expect(devtools.getAttribute('aria-checked')).toBe('false');
        expect(wordBeside(devtools)).toBe(state('off'));
        expect(wordBeside(screen.getByRole('switch', { name: m('Record') }))).toBe(state('on'));
        expect(wordBeside(screen.getByRole('switch', { name: /Notes/ }))).toBe(state('on'));
        cleanup();

        renderPage({ shown: true, href: '/super-admin/devtools' }, false);
        expect(wordBeside(screen.getByRole('switch', { name: t('Tools available') }))).toBe(state('on'));
        expect(wordBeside(screen.getByRole('switch', { name: m('Record') }))).toBe(state('off'));
    });
});
