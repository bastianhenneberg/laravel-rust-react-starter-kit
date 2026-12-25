import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import Index from '@/pages/service-accounts/Index';
import { type ListedAccount, type PageProps } from '@/wayfinder/pages';

const importer: ListedAccount = {
    name: 'Import',
    description: 'Liest die Warenwirtschaft',
    is_active: true,
    may_act_as_super_admin: false,
    roles: ['Importer'],
    tokens: 2,
    last_used_at: null,
    href: '/administration/service-accounts/1/edit',
};

const props: PageProps<'service-accounts/Index'> = {
    accounts: [
        importer,
        {
            ...importer,
            name: 'Wartung',
            description: null,
            is_active: false,
            may_act_as_super_admin: true,
            href: '/administration/service-accounts/2/edit',
        },
    ],
    pages: { current: 1, last: 1, total: 2, previous: null, next: null },
    query: { search: null, status: null, sort: 'name', direction: 'asc' },
    statuses: ['active', 'inactive'],
    create: '/administration/service-accounts/create',
};

describe.each(locales)('service-accounts/Index (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

    it('lists the accounts, each opening its page, with what tells them apart', () => {
        setPage(locale);
        render(<Index {...props} />);

        const table = screen.getByRole('table', { name: t('Service accounts') });
        expect(within(table).getByRole('link', { name: 'Import' }).getAttribute('href')).toBe(importer.href);
        expect(within(table).getByText('Liest die Warenwirtschaft')).toBeTruthy();
        expect(within(table).getByText(t('Deactivated'))).toBeTruthy();
        expect(within(table).getByText(t('Super admin'))).toBeTruthy();
        expect(within(table).getAllByText(t('Never')).length).toBe(2);
        expect(screen.getByRole('link', { name: t('New service account') }).getAttribute('href')).toBe(props.create);
        expect(screen.getByLabelText(t('Search name or description'))).toBeTruthy();
        expect(screen.getByRole('combobox', { name: t('Status') })).toBeTruthy();
    });

    it('says when no account matches', () => {
        setPage(locale);
        render(<Index {...props} accounts={[]} />);

        expect(screen.getByText(t('No service accounts found.'))).toBeTruthy();
    });
});
