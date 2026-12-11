import { dataTableMessages } from '@/components/data-table/i18n';
import { locales, setPage, wording } from '@/tests/page';
import { router } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeAll, describe, expect, it, vi } from 'vite-plus/test';

import PackageUi from '@/components/package-ui';
import Actions from '@/pages/vendor/mcp-access/Actions';
import { messages } from '@/vendor/mcp-access/i18n';

const action = {
    id: 1,
    created_at: '2026-12-04T09:30:00Z',
    holder: 'Ada Lovelace',
    holder_href: null,
    holder_kind: null,
    via_browser: false,
    by: null,
    token: 'Laptop',
    tool: 'users_update',
    arguments: { name: 'Nora' },
    outcome: 'done' as const,
};

const get = vi.spyOn(router, 'get');

const props = {
    actions: [action],
    pages: { current: 1, last: 1, total: 1, previous: null, next: null },
    query: {
        holder: null,
        token: null,
        tool: null,
        outcome: null,
        from: null,
        to: null,
        sort: 'created' as const,
        direction: 'desc' as const,
    },
    holders: [{ id: 'user:2', name: 'Ada Lovelace' }],
    tokens: [],
    tools: ['users_update'],
    outcomes: ['done', 'invalid', 'denied', 'failed'] as const,
    token_list: '/administration/mcp/tokens',
};

// The calendar loads when a date filter opens; loaded once ahead, a cold start doesn't outlast the wait for it...
beforeAll(() => import('@/components/data-table/day-picker'));

describe.each(locales)('MCP log (%s)', (locale) => {
    const t = (key: string) => wording(messages, locale, `mcp-access.overview.${key}`);

    function renderActions(changes: Partial<Parameters<typeof Actions>[0]> = {}) {
        setPage(locale);
        render(
            <PackageUi>
                <Actions {...props} {...changes} outcomes={[...props.outcomes]} />
            </PackageUi>,
        );
    }

    it('lists whose token did what, with the filters but no token filter before a holder is chosen', () => {
        renderActions();

        expect(screen.getByRole('heading', { name: t('actions_title') })).toBeTruthy();
        expect(screen.getByText('users_update')).toBeTruthy();
        expect(screen.getByText(/Ada Lovelace/)).toBeTruthy();
        for (const filter of ['holder', 'tool', 'outcome']) {
            expect(screen.getByRole('combobox', { name: t(filter) })).toBeTruthy();
        }
        expect(screen.queryByRole('combobox', { name: t('token') })).toBeNull();
        expect(screen.queryByRole('button', { name: dataTableMessages[locale]['data_table.reset'] })).toBeNull();
    });

    it('narrows to a holder’s tokens and a period, keeping the other filters, and offers to reset', async () => {
        vi.useFakeTimers({ toFake: ['Date'] });
        vi.setSystemTime(new Date(2026, 11, 5, 12));
        const user = userEvent.setup();
        renderActions({
            query: { ...props.query, holder: 'user:2', outcome: 'denied' },
            tokens: [{ id: 7, name: 'Laptop' }],
        });

        expect(screen.getByRole('combobox', { name: t('token') })).toBeTruthy();
        expect(screen.getByRole('button', { name: dataTableMessages[locale]['data_table.reset'] })).toBeTruthy();

        await user.click(screen.getByLabelText(t('from')));
        await user.click(within((await screen.findAllByRole('gridcell', { name: '1' }))[0]).getByRole('button'));
        vi.useRealTimers();
        expect(get).toHaveBeenCalledWith(
            '/',
            { holder: 'user:2', outcome: 'denied', from: '2026-12-01', sort: 'created', direction: 'desc' },
            expect.objectContaining({ preserveState: true }),
        );
    });
});
