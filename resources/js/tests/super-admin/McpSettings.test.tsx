import { locales, setPage, text, wording } from '@/tests/page';
import { router } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import PackageUi from '@/components/package-ui';
import Settings from '@/pages/vendor/mcp-access/Settings';
import { messages as signIn } from '@/vendor/authentication/i18n';
import { messages } from '@/vendor/mcp-access/i18n';

const patch = vi.spyOn(router, 'patch');
const areas = [
    { name: 'profile', label: 'Profile', state: 'on' },
    { name: 'users', label: 'Users', state: 'read_only' },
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

    it('switches MCP as a whole and leaves the areas alone', async () => {
        const user = renderPage();
        const toggle = screen.getByRole('switch', { name: t('enabled') });
        expect(toggle.getAttribute('aria-checked')).toBe('true');

        await user.click(toggle);

        expect(patch).toHaveBeenCalledWith(
            '/super-admin/mcp/settings',
            { enabled: false, enabled_seen: true },
            expect.anything(),
        );
    });

    it('shows each area in its state and switches one at a time', async () => {
        const user = renderPage(false);
        const users = screen.getByRole('radiogroup', { name: text(locale, 'Users') });

        expect(
            (within(users).getByRole('radio', { name: t('states.read_only') }) as HTMLInputElement).getAttribute(
                'aria-checked',
            ),
        ).toBe('true');

        await user.click(within(users).getByRole('radio', { name: t('states.off') }));

        expect(patch).toHaveBeenCalledWith(
            '/super-admin/mcp/settings',
            { areas: { users: 'off' }, areas_seen: { users: 'read_only' } },
            expect.anything(),
        );
    });

    it('lets a super admin confirm who they are where the server asks for it', async () => {
        setPage(locale, {
            confirmation: {
                action: '/profile/confirm-password',
                confirmed: false,
                needs_code: false,
                providers: null,
                code: null,
                passkey: null,
            },
        });
        render(
            <PackageUi>
                <Settings enabled={false} areas={[...areas]} states={['on', 'read_only', 'off']} action="/settings" />
            </PackageUi>,
        );

        expect(await screen.findByLabelText(wording(signIn, locale, 'authentication.confirm.password'))).toBeTruthy();
    });
});
