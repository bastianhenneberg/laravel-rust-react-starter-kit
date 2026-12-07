import { dataTableMessages } from '@/components/data-table/i18n';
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
    const t = (key: string) => text(locale, `app.users.${key}`);

    it('lists the users sorted by name, each opening their page, with search and filters', () => {
        setPage(locale);
        render(<Index {...props} />);

        const table = screen.getByRole('table', { name: t('title') });
        expect(within(table).getByRole('link', { name: 'Ada Lovelace' }).getAttribute('href')).toBe(ada.href);
        expect(within(table).getAllByRole('columnheader')[0].getAttribute('aria-sort')).toBe('ascending');
        expect(within(table).getByText(t('inactive'))).toBeTruthy();
        expect(screen.getByLabelText(t('search'))).toBeTruthy();
        expect(screen.getByRole('combobox', { name: t('status') })).toBeTruthy();
        expect(screen.getByRole('combobox', { name: t('role') })).toBeTruthy();
        expect(screen.getByText({ de: '2 Einträge', en: '2 entries' }[locale])).toBeTruthy();
    });

    it('says when no user matches', () => {
        setPage(locale);
        render(<Index {...props} users={[]} query={{ ...props.query, search: 'nobody' }} />);

        expect(screen.getByText(t('empty'))).toBeTruthy();
        expect(screen.getByRole('button', { name: dataTableMessages[locale]['data_table.reset'] })).toBeTruthy();
    });
});
