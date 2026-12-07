import { locales, setPage, text, wording } from '@/tests/page';
import { router } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import Settings from '@/pages/vendor/mcp-access/Settings';
import { messages } from '@/vendor/mcp-access/i18n';

const put = vi.spyOn(router, 'put');
const areas = [
    { name: 'profile', label: 'app.mcp.areas.profile', state: 'on' },
    { name: 'users', label: 'app.mcp.areas.users', state: 'read_only' },
] as const;

describe.each(locales)('vendor/mcp-access/Settings (%s)', (locale) => {
    const t = (key: string) => wording(messages, locale, `mcp-access.settings.${key}`);

    function renderPage(enabled = true) {
        setPage(locale);
        render(
            <Settings
                enabled={enabled}
                areas={[...areas]}
                states={['on', 'read_only', 'off']}
                action="/super-admin/mcp/settings"
            />,
        );

        return userEvent.setup();
    }

    it('switches MCP as a whole and keeps the areas as they are', async () => {
        const user = renderPage();
        const toggle = screen.getByRole('switch', { name: t('enabled') });
        expect(toggle.getAttribute('aria-checked')).toBe('true');

        await user.click(toggle);

        expect(put).toHaveBeenCalledWith(
            '/super-admin/mcp/settings',
            { enabled: false, areas: { profile: 'on', users: 'read_only' } },
            expect.anything(),
        );
    });

    it('shows each area in its state and switches one at a time', async () => {
        const user = renderPage(false);
        const users = screen.getByRole('radiogroup', { name: text(locale, 'app.mcp.areas.users') });

        expect(
            (within(users).getByRole('radio', { name: t('states.read_only') }) as HTMLInputElement).getAttribute(
                'aria-checked',
            ),
        ).toBe('true');

        await user.click(within(users).getByRole('radio', { name: t('states.off') }));

        expect(put).toHaveBeenCalledWith(
            '/super-admin/mcp/settings',
            { enabled: false, areas: { profile: 'on', users: 'off' } },
            expect.anything(),
        );
    });
});
