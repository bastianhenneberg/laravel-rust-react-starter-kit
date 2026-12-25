import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import Index from '@/pages/users/Index';
import { type ListedUser, type PageProps } from '@/wayfinder/pages';

const ada: ListedUser = {
    name: 'Ada Lovelace',
    email: 'ada@example.com',
    is_active: true,
    verified: true,
    two_factor: true,
    is_super_admin: false,
    roles: ['Vertrieb'],
    avatar: null,
    href: '/administration/users/2/edit',
};

const props: PageProps<'users/Index'> = {
    users: [
        ada,
        { ...ada, name: 'Bob', email: 'bob@example.com', is_active: false, href: '/administration/users/3/edit' },
    ],
    pages: { current: 1, last: 1, total: 2, previous: null, next: null },
    query: { search: null, status: null, role: null, sort: 'name', direction: 'asc' },
    statuses: ['active', 'inactive'],
    roles: [{ id: 4, name: 'Vertrieb' }],
    create: '/administration/users/create',
};

describe.each(locales)('users/Index (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

    it('lists the users sorted by name, each opening their page, with search and filters', () => {
        setPage(locale);
        render(<Index {...props} />);

        const table = screen.getByRole('table', { name: t('Users') });
        expect(within(table).getByRole('link', { name: 'Ada Lovelace' }).getAttribute('href')).toBe(ada.href);
        expect(within(table).getAllByRole('columnheader')[0].getAttribute('aria-sort')).toBe('ascending');
        expect(screen.getByLabelText(t('Search name or email'))).toBeTruthy();
        expect(screen.getByRole('combobox', { name: t('Status') })).toBeTruthy();
        expect(screen.getByRole('combobox', { name: t('Role') })).toBeTruthy();
        expect(screen.getByText({ de: '2 Einträge', en: '2 entries' }[locale])).toBeTruthy();
        // On a phone there is only the name's column, so nothing to choose from.
        const choice = screen.getByRole('button', { name: text(locale, 'Show or hide columns') });
        expect(choice.className).toContain('max-sm:hidden');
    });

    it.each<[{ is_active: boolean; verified: boolean }, TranslationKey]>([
        [{ is_active: true, verified: true }, 'Active'],
        [{ is_active: false, verified: true }, 'deactivated'],
        [{ is_active: true, verified: false }, 'Awaiting password'],
        [{ is_active: false, verified: false }, 'Not verified'],
    ])('says what state %o is in, on a phone beside the name instead of in a column', (state, word) => {
        setPage(locale);
        render(<Index {...props} users={[{ ...ada, ...state }]} />);

        const [name, , , status] = within(screen.getByRole('table')).getAllByRole('cell');
        expect(within(name).getByText(t(word)).closest('.md\\:hidden')).toBeTruthy();
        expect(within(status).getByText(t(word))).toBeTruthy();
        expect(status.className).toContain('hidden md:table-cell');
    });

    it('says when no user matches', () => {
        setPage(locale);
        render(<Index {...props} users={[]} query={{ ...props.query, search: 'nobody' }} />);

        expect(screen.getByText(t('No users found.'))).toBeTruthy();
        expect(screen.getByRole('button', { name: text(locale, 'Reset filters') })).toBeTruthy();
    });
});
