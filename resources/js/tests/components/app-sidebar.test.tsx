import AppLayout from '@/layouts/app-layout';
import { locales, setPage, text } from '@/tests/page';
import { router, usePage } from '@inertiajs/react';
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vite-plus/test';

// Inertia's own router begins the visits here and tells of each one; the tests call them off before they reach a
// server.
vi.spyOn(router, 'visit').mockRestore();

const width = window.innerWidth;
const begun = vi.fn();
let stopWatching: () => void;

beforeEach(() => {
    begun.mockClear();
    stopWatching = router.on('before', ({ detail: { visit } }) => {
        begun(visit.method, visit.url.pathname);
        return false;
    });
    window.innerWidth = 390;
});

afterEach(() => {
    stopWatching();
    window.innerWidth = width;
});

async function openMenu(locale: string) {
    setPage(locale, {
        auth: { user: { name: 'Ada', email: 'ada@example.com', avatar: null } },
        navigation: [{ title: 'Notes', href: '/notes', icon: 'notebook-pen' }],
        administration: null,
        sidebar_open: true,
        module_links: [],
    });
    render(<AppLayout>{null}</AppLayout>);
    await userEvent.click(screen.getByRole('button', { name: text(locale, 'Toggle sidebar') }));
    await screen.findByRole('dialog');
}

it.each(locales)('closes the menu on a phone when one of its entries is opened (%s)', async (locale) => {
    await openMenu(locale);

    await userEvent.click(screen.getByRole('link', { name: 'Notes' }));

    expect(begun).toHaveBeenLastCalledWith('get', '/notes');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
});

it.each([
    ['a part that loads in the background', () => router.visit('/', { only: ['notes'], async: true })],
    ['a prefetched link', () => router.prefetch('/notes')],
    ['signing out', () => router.visit('/logout', { method: 'post' })],
])('leaves the menu open on a phone for %s', async (_, begin) => {
    await openMenu('en');
    begun.mockClear();

    await act(async () => begin());

    expect(begun).toHaveBeenCalledOnce();
    expect(screen.getByRole('dialog').getAttribute('data-state')).toBe('open');
});

/** Tells of a page shown the way Inertia's router does: by going back or forward, or by a visit that ended. */
function showPage(type: 'history' | 'visit') {
    document.dispatchEvent(new CustomEvent('inertia:navigate', { detail: { page: usePage(), type } }));
}

it('closes the menu on a phone when the browser goes back or forward', async () => {
    await openMenu('en');

    act(() => showPage('history'));

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
});

it('leaves the menu open on a phone when a visit in the background shows its page', async () => {
    await openMenu('en');

    act(() => showPage('visit'));

    expect(screen.getByRole('dialog').getAttribute('data-state')).toBe('open');
});
