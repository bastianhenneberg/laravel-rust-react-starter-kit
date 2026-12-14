import { locales, setPage, wording } from '@/tests/page';
import { router } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import PackageUi from '@/components/package-ui';
import Tokens from '@/pages/vendor/mcp-access/Tokens';
import { messages } from '@/vendor/mcp-access/i18n';

const token = {
    id: 7,
    name: 'Laptop',
    areas: [{ name: 'profile', label: 'app.mcp.areas.profile' }],
    every_area: false,
    access: 'read_write' as const,
    created_at: '2026-11-14T10:00:00Z',
    last_used_at: null,
    last_client: null,
    connected: false,
    expires_at: '2027-03-05T12:00:00Z',
    expired: false,
    revoke: '/administration/mcp/tokens/7',
    holder: { name: 'Ada Lovelace', href: null, kind: null },
};

const remove = vi.spyOn(router, 'delete');

const props = {
    tokens: [token],
    pages: { current: 1, last: 1, total: 1, previous: null, next: null },
    query: { holder: null, status: null, sort: 'last_used' as const, direction: 'desc' as const },
    holders: [{ id: 'user:2', name: 'Ada Lovelace' }],
    statuses: ['connected', 'idle', 'expired'] as const,
    revoke_all: null,
    holder_name: null,
    log: '/administration/mcp/actions',
};

describe.each(locales)('MCP access (%s)', (locale) => {
    const t = (key: string, replace?: Record<string, string>) =>
        wording(messages, locale, `mcp-access.overview.${key}`, replace);

    function renderTokens(changes: Partial<Parameters<typeof Tokens>[0]> = {}) {
        setPage(locale);
        render(
            <PackageUi>
                <Tokens {...props} {...changes} statuses={[...props.statuses]} />
            </PackageUi>,
        );

        return userEvent.setup();
    }

    it('lists everyone’s tokens with their holder, filters and the way to the log', () => {
        renderTokens();

        expect(screen.getByRole('heading', { name: t('tokens_title') })).toBeTruthy();
        expect(screen.getAllByText('Ada Lovelace')).toHaveLength(2);
        expect(
            screen
                .getByRole('columnheader', {
                    name: new RegExp(messages[locale]['mcp-access.tokens.columns.last_used']),
                })
                .getAttribute('aria-sort'),
        ).toBe('descending');
        expect(screen.getByRole('combobox', { name: t('holder') })).toBeTruthy();
        expect(screen.getByRole('combobox', { name: t('status') })).toBeTruthy();
        expect(
            screen
                .getByRole('link', { name: wording(messages, locale, 'mcp-access.overview.actions_title') })
                .getAttribute('href'),
        ).toBe(props.log);
        expect(screen.queryByRole('button', { name: t('revoke_all', { name: 'Ada Lovelace' }) })).toBeNull();
    });

    it('revokes every token of the chosen holder only after asking', async () => {
        const user = renderTokens({
            query: { ...props.query, holder: 'user:2' },
            revoke_all: '/administration/mcp/holders/user/2/tokens',
            holder_name: 'Ada Lovelace',
        });

        await user.click(screen.getByRole('button', { name: t('revoke_all', { name: 'Ada Lovelace' }) }));
        const dialog = screen.getByRole('alertdialog', { name: t('revoke_all_title', { name: 'Ada Lovelace' }) });
        expect(within(dialog).getByText(t('revoke_all_hint'))).toBeTruthy();
        expect(remove).not.toHaveBeenCalled();

        await user.click(within(dialog).getByRole('button', { name: t('revoke_all_confirm') }));
        expect(remove).toHaveBeenCalledWith('/administration/mcp/holders/user/2/tokens', expect.anything());
    });
});
