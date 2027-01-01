import { type TranslationKey } from '@/lib/i18n';
import { type DataTableColumn, DataTable, type TableQuery } from '@/components/data-table/data-table';
import { DataTableDate, DataTableSearch, DataTableSelect } from '@/components/data-table/filters';
import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vite-plus/test';

interface Person {
    id: number;
    name: string;
    email: string;
}

const people: Person[] = [
    { id: 1, name: 'Ada', email: 'ada@example.com' },
    { id: 2, name: 'Bob', email: 'bob@example.com' },
];

const columns: DataTableColumn<Person>[] = [
    { id: 'name', header: 'Name', cell: (person) => person.name, sortable: true },
    { id: 'email', header: 'E-Mail', cell: (person) => person.email, sortable: true, showFrom: 'md' },
    { id: 'created', header: 'Created', cell: () => 'today', sortable: 'desc-first' },
];

const get = vi.spyOn(router, 'get');

const pages = { current: 2, last: 3, total: 55, previous: '/people?page=1', next: '/people?page=3' };

// The calendar loads when a date filter opens; loaded once ahead, a cold start doesn't outlast the wait for it.
beforeAll(() => import('@/components/data-table/day-picker'));

describe.each(locales)('Data table (%s)', (locale) => {
    const t = (key: TranslationKey, replace?: Record<string, string | number>) => text(locale, key, replace);

    beforeEach(() => {
        localStorage.clear();
        get.mockClear();
    });

    function renderTable(query: TableQuery | undefined, rows = people, filters?: React.ReactNode, shown = pages) {
        setPage(locale);
        render(
            <DataTable
                id="people"
                label="People"
                columns={columns}
                rows={rows}
                rowKey={(person) => person.id}
                empty="Nobody yet."
                query={query}
                pages={query ? shown : undefined}
                filters={filters}
            />,
        );

        return userEvent.setup();
    }

    it('shows the rows, says how the server sorted them and sorts anew through the URL', async () => {
        const user = renderTable({ sort: 'name', direction: 'asc', page: 2 });
        const table = screen.getByRole('table', { name: 'People' });

        expect(within(table).getByText('Ada')).toBeTruthy();
        expect(within(table).getAllByRole('columnheader')[0].getAttribute('aria-sort')).toBe('ascending');

        await user.click(screen.getByRole('button', { name: 'Name' }));
        expect(get).toHaveBeenLastCalledWith(
            '/',
            { sort: 'name', direction: 'desc' },
            expect.objectContaining({ preserveState: true, replace: false }),
        );

        await user.click(screen.getByRole('button', { name: 'Created' }));
        expect(get).toHaveBeenLastCalledWith('/', { sort: 'created', direction: 'desc' }, expect.anything());
    });

    it.each([
        [0, { de: '0 Einträge', en: '0 entries' }],
        [1, { de: '1 Eintrag', en: '1 entry' }],
        [2, { de: '2 Einträge', en: '2 entries' }],
        // ...and writes the number as the language does, as the server does in its messages.
        [1234, { de: '1.234 Einträge', en: '1,234 entries' }],
    ])('counts %i entries in the right number', (total, said) => {
        renderTable({}, people.slice(0, total), undefined, { ...pages, current: 1, last: 1, total });

        expect(screen.getByRole('navigation', { name: t('Pages') }).textContent).toContain(said[locale]);
    });

    it('pages with the links the server made and counts the entries', () => {
        renderTable({ sort: 'name', direction: 'asc', page: 2 });
        const nav = screen.getByRole('navigation', { name: t('Pages') });

        expect(within(nav).getByText(new RegExp({ de: '55 Einträge', en: '55 entries' }[locale]))).toBeTruthy();
        expect(within(nav).getByText(new RegExp(t('Page :current of :last', { current: 2, last: 3 })))).toBeTruthy();
        expect(
            within(nav)
                .getByRole('link', { name: t('Next') })
                .getAttribute('href'),
        ).toBe(pages.next);
    });

    it('offers to hide columns only when there are at least two to choose from', () => {
        setPage(locale);
        render(
            <DataTable
                id="few"
                label="Few"
                columns={columns.slice(0, 2)}
                rows={people}
                rowKey={(person) => person.id}
                empty="Nobody yet."
                query={{ sort: 'name', direction: 'asc' }}
                pages={pages}
            />,
        );

        expect(screen.queryByRole('button', { name: t('Show or hide columns') })).toBeNull();
    });

    it('says when the list is empty', () => {
        renderTable({ sort: 'name', direction: 'asc' }, []);

        expect(screen.getByText('Nobody yet.')).toBeTruthy();
    });

    it('hides a column on request and remembers it', async () => {
        const user = renderTable({ sort: 'name', direction: 'asc' });

        await user.click(screen.getByRole('button', { name: t('Show or hide columns') }));
        await user.click(screen.getByRole('menuitemcheckbox', { name: 'E-Mail' }));

        expect(screen.queryByRole('columnheader', { name: /E-Mail/ })).toBeNull();
        expect(JSON.parse(localStorage.getItem('data-table:people:columns') ?? '{}')).toEqual({ email: false });
        expect(screen.queryByRole('menuitemcheckbox', { name: 'Name' })).toBeNull();
    });

    it('shows a chosen day in the language of the app, not of the browser', () => {
        renderTable({ from: '2026-12-01' }, people, <DataTableDate name="from" label="From" />);

        expect(screen.getByLabelText('From').textContent).toBe(locale === 'de' ? '01.12.2026' : 'Dec 1, 2026');
    });

    it('names the months of its calendar in the language of the app', async () => {
        const user = renderTable({ from: '2026-12-01' }, people, <DataTableDate name="from" label="From" />);
        await user.click(screen.getByLabelText('From'));

        const month = await screen.findByRole('combobox', { name: /month|monat/i });
        expect(within(month).getByRole('option', { selected: true }).textContent).toBe(locale === 'de' ? 'Dez' : 'Dec');
    });

    it('reaches the years ahead and opens on a day in one of them', async () => {
        const next = new Date().getFullYear() + 1;
        const user = renderTable({ from: `${next}-02-01` }, people, <DataTableDate name="from" label="From" />);
        await user.click(screen.getByLabelText('From'));

        const year = await screen.findByRole('combobox', { name: /year|jahr/i });
        expect(within(year).getByRole('option', { selected: true }).textContent).toBe(String(next));
        expect(within(year).getByRole('option', { name: String(next + 9) })).toBeDefined();
        const month = screen.getByRole('combobox', { name: /month|monat/i });
        expect(within(month).getByRole('option', { selected: true }).textContent).toBe('Feb');
    });

    it("on New Year's Eve, lets a day in January of the next year be chosen", async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        vi.setSystemTime(new Date(2026, 11, 31, 23, 30));
        const user = renderTable({ from: null }, people, <DataTableDate name="from" label="From" />);
        await user.click(screen.getByLabelText('From'));

        const year = await screen.findByRole('combobox', { name: /year|jahr/i });
        await user.selectOptions(year, '2027');
        const month = screen.getByRole('combobox', { name: /month|monat/i });
        await user.selectOptions(month, within(month).getAllByRole('option')[0]);
        await user.click(within((await screen.findAllByRole('gridcell', { name: '15' }))[0]).getByRole('button'));
        expect(get).toHaveBeenLastCalledWith('/', { from: '2027-01-15' }, expect.anything());
        vi.useRealTimers();
    });

    it('filters through the URL from the first page on, and resets only the filters', async () => {
        vi.useFakeTimers({ shouldAdvanceTime: true });
        vi.setSystemTime(new Date(2026, 11, 5, 12));
        const user = renderTable(
            { sort: 'email', direction: 'desc', page: 3, from: null, search: 'ad', role: null },
            people,
            <>
                <DataTableDate name="from" label="From" />
                <DataTableSearch />
                <DataTableSelect name="role" label="Role" options={[{ value: 4, label: 'Sales' }]} />
            </>,
        );

        await user.click(screen.getByLabelText('From'));
        await user.click(within((await screen.findAllByRole('gridcell', { name: '1' }))[0]).getByRole('button'));
        expect(get).toHaveBeenLastCalledWith(
            '/',
            { sort: 'email', direction: 'desc', from: '2026-12-01', search: 'ad' },
            expect.objectContaining({ replace: false }),
        );

        // The first step of a search adds an entry to the history, the following ones replace it.
        const search = screen.getByLabelText(t('Search'));
        await user.type(search, 'a');
        await act(() => vi.advanceTimersByTimeAsync(300));
        expect(get).toHaveBeenLastCalledWith(
            '/',
            { sort: 'email', direction: 'desc', search: 'ada' },
            expect.objectContaining({ replace: false }),
        );
        await user.type(search, 'm');
        await act(() => vi.advanceTimersByTimeAsync(300));
        expect(get).toHaveBeenLastCalledWith(
            '/',
            { sort: 'email', direction: 'desc', search: 'adam' },
            expect.objectContaining({ replace: true }),
        );
        // ...until the field is left: a new search begins a new entry.
        fireEvent.blur(search);
        await user.type(search, 's');
        await act(() => vi.advanceTimersByTimeAsync(300));
        expect(get).toHaveBeenLastCalledWith(
            '/',
            { sort: 'email', direction: 'desc', search: 'adams' },
            expect.objectContaining({ replace: false }),
        );
        vi.useRealTimers();

        await user.click(screen.getByRole('button', { name: t('Reset filters') }));
        expect(get).toHaveBeenLastCalledWith('/', { sort: 'email', direction: 'desc' }, expect.anything());
    });

    it('is a plain list without a toolbar or pages when the server neither sorts nor pages it', () => {
        renderTable(undefined);

        expect(screen.queryByRole('group', { name: t('Filters') })).toBeNull();
        expect(screen.queryByRole('navigation')).toBeNull();
        expect(screen.getByText('Bob')).toBeTruthy();
    });

    it('marks the list busy while the server answers', () => {
        const listeners: Record<string, () => void> = {};
        const on = vi.spyOn(router, 'on').mockImplementation(((event: string, listener: () => void) => {
            listeners[event] = listener;

            return () => undefined;
        }) as typeof router.on);
        renderTable({ sort: 'name', direction: 'asc' });

        act(() => listeners.start());
        expect(screen.getByRole('status').textContent).toBe(t('Loading…'));
        act(() => listeners.finish());
        expect(screen.queryByRole('status')).toBeNull();
        on.mockRestore();
    });
});
