import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { cleanup, render, screen } from '@testing-library/react';
import { messages } from '@/vendor/mcp-access/i18n';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import Form from '@/pages/service-accounts/Form';
import { type AccountClients, type EditedAccount } from '@/wayfinder/pages';

const account: EditedAccount = {
    name: 'Import',
    description: 'Liest die Warenwirtschaft',
    is_active: true,
    may_act_as_super_admin: false,
    mcp: {
        tokens: [],
        actions: [],
        areas: [{ name: 'users', label: 'Users', preselected: true, closed: false }],
        lifetimes: [90, 30, 365],
        enabled: true,
        may_issue: true,
        action: '/administration/service-accounts/1/mcp-tokens',
    },
    mcp_log: '/administration/mcp/actions?holder=service_account:1',
    destroy: '/administration/service-accounts/1',
    locked: false,
    lacking: [],
};
const clients: AccountClients = {
    clients: [
        {
            name: 'Nightly',
            client_id: 'oauth_abc',
            created_at: '2026-12-07T08:00:00Z',
            rotate: '/administration/service-accounts/1/oauth-clients/3/secret',
            destroy: '/administration/service-accounts/1/oauth-clients/3',
        },
    ],
    create: '/administration/service-accounts/1/oauth-clients',
};
const access = { roles: [], assigned: [], direct: [], groups: [], switched_off: [] };
const confirmation = { action: '/profile/confirm-password', confirmed: false, needs_code: false, passkey: null };
const remove = vi.spyOn(router, 'delete');

function renderForm(locale: string, props: Partial<Parameters<typeof Form>[0]> = {}) {
    setPage(locale);
    render(
        <Form
            account={account}
            access={access}
            super_admin={false}
            confirmation={confirmation}
            action="/administration/service-accounts/1"
            back="/administration/service-accounts"
            clients={clients}
            {...props}
        />,
    );
}

describe.each(locales)('service-accounts/Form (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.service_accounts.${key}`, { name: account.name });

    it('starts a new account switched on, without the super admin box for others', () => {
        renderForm(locale, { account: null });

        expect(screen.getByRole('heading', { name: t('new') })).toBeTruthy();
        expect(screen.getByRole('checkbox', { name: t('active') }).getAttribute('aria-checked')).toBe('true');
        expect(screen.queryByRole('checkbox', { name: t('super_admin') })).toBeNull();
        expect(screen.queryByText(t('tokens_title'))).toBeNull();
    });

    it('offers the super admin box to a super admin only', () => {
        renderForm(locale, { super_admin: true });

        expect(screen.getByRole('checkbox', { name: t('super_admin') })).toBeTruthy();
        expect(screen.getByText(t('super_admin_hint'))).toBeTruthy();
    });

    it('shows the account’s tokens, its log, and deletes it only on confirmation', async () => {
        renderForm(locale);

        expect(await screen.findByText(t('tokens_title'))).toBeTruthy();
        expect(screen.getByRole('link', { name: t('log') }).getAttribute('href')).toBe(account.mcp_log);
        expect(screen.getByRole('heading', { name: t('log_title') })).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: t('delete') }));
        expect(screen.getByRole('alertdialog', { name: t('delete_title') })).toBeTruthy();
        expect(remove).not.toHaveBeenCalled();

        await userEvent.click(screen.getByRole('button', { name: t('delete_confirm') }));
        expect(remove).toHaveBeenCalledWith(account.destroy, expect.anything());
    });

    it('lets whoever holds less only look', async () => {
        renderForm(locale, {
            account: { ...account, locked: true, lacking: ['MCP'], mcp: { ...account.mcp, may_issue: false } },
        });

        expect(screen.getByText(text(locale, 'app.users.locked'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('save') })).toBeNull();
        expect(screen.queryByRole('button', { name: t('delete') })).toBeNull();
        expect(screen.getByRole('textbox', { name: t('name') }).closest('fieldset')?.disabled).toBe(true);
        // ...nor is offered a token they can't make.
        expect(await screen.findByText(t('tokens_hint_locked'))).toBeTruthy();
        expect(screen.queryByText(t('tokens_hint'))).toBeNull();
    });

    it('offers a new token only to whoever may use MCP, saying why not', async () => {
        const newToken = { name: messages[locale]['mcp-access.tokens.new'] };
        renderForm(locale);
        expect(await screen.findByRole('button', newToken)).toBeTruthy();
        cleanup();

        renderForm(locale, { account: { ...account, mcp: { ...account.mcp, may_issue: false } } });

        expect(await screen.findByText(t('tokens_hint_without_mcp'))).toBeTruthy();
        expect(screen.queryByRole('button', newToken)).toBeNull();
        expect(screen.getByRole('button', { name: t('save') })).toBeTruthy();
    });

    it('offers no new token to an account whose rights open no area, saying why', async () => {
        const newToken = { name: messages[locale]['mcp-access.tokens.new'] };
        renderForm(locale, { account: { ...account, mcp: { ...account.mcp, areas: [] } } });

        expect(await screen.findByText(t('tokens_hint_without_areas'))).toBeTruthy();
        expect(screen.queryByText(t('tokens_hint'))).toBeNull();
        expect(screen.queryByRole('button', newToken)).toBeNull();
    });
});

describe.each(locales)('service-accounts/Form active box (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.service_accounts.${key}`);
    const put = vi.spyOn(router, 'put');

    it.each([
        [false, 'unticked'],
        [true, 'ticked'],
    ])('sends is_active as %s when %s, as a box sends nothing unticked', async (active) => {
        renderForm(locale);

        if (!active) {
            await userEvent.click(screen.getByRole('checkbox', { name: t('active') }));
        }
        await userEvent.click(screen.getByRole('button', { name: t('save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/service-accounts/1',
            expect.objectContaining({ is_active: active }),
            expect.anything(),
        );
    });

    it('confirms the password apart from the form, which sends none, and shows why a save was refused', async () => {
        // As the server words it, in the language of the request, so the page shows it as it comes.
        const refused = 'Confirm your password first.';
        setPage(locale, { errors: { confirmation: refused } });
        render(
            <Form
                account={account}
                access={access}
                super_admin={false}
                confirmation={confirmation}
                action="/administration/service-accounts/1"
                back="/administration/service-accounts"
            />,
        );

        const password = document.getElementById('confirm_password') as HTMLInputElement;
        expect(password.closest('form')?.querySelector('#name')).toBeNull();
        expect(screen.getByText(refused)).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: t('save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/service-accounts/1',
            expect.not.objectContaining({ current_password: expect.anything() }),
            expect.anything(),
        );
    });

    it('sends empty lists and leaves out the super admin box it does not show', async () => {
        renderForm(locale);

        await userEvent.click(screen.getByRole('button', { name: t('save') }));

        const [, data] = put.mock.lastCall ?? [];
        expect(data).toEqual(expect.objectContaining({ roles: [], permissions: [] }));
        expect(data).not.toHaveProperty('may_act_as_super_admin');
    });

    it.each([
        [false, 'unticked'],
        [true, 'ticked'],
    ])('sends the super admin box as %s when %s', async (acting) => {
        renderForm(locale, { super_admin: true, account: { ...account, may_act_as_super_admin: !acting } });

        await userEvent.click(screen.getByRole('checkbox', { name: t('super_admin') }));
        await userEvent.click(screen.getByRole('button', { name: t('save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/service-accounts/1',
            expect.objectContaining({ may_act_as_super_admin: acting }),
            expect.anything(),
        );
    });
});

describe.each(locales)('service-accounts/Form clients (%s)', (locale) => {
    const t = (key: string, name = 'Nightly') => text(locale, `app.oauth_clients.${key}`, { name });
    const rotate = vi.spyOn(router, 'put');
    const post = vi.spyOn(router, 'post');

    it('lists the clients and makes a new one with its name', async () => {
        renderForm(locale);

        expect(await screen.findByText(t('title'))).toBeTruthy();
        expect(screen.getByText(t('hint'))).toBeTruthy();
        expect(screen.getAllByText('oauth_abc').length).toBeGreaterThan(0);

        await userEvent.click(screen.getByRole('button', { name: t('new') }));
        const create = screen.getByRole('button', { name: t('create') });
        expect(create.hasAttribute('disabled')).toBe(true);
        await userEvent.type(screen.getByRole('textbox', { name: t('name') }), 'Backup');
        await userEvent.click(create);

        expect(post).toHaveBeenLastCalledWith(
            clients.create,
            { name: 'Backup' },
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('gives a new secret only on confirmation', async () => {
        renderForm(locale);

        await userEvent.click(await screen.findByRole('button', { name: t('rotate') }));
        expect(screen.getByRole('alertdialog', { name: t('rotate_title') })).toBeTruthy();
        expect(rotate).not.toHaveBeenCalled();
        await userEvent.click(screen.getByRole('button', { name: t('rotate_confirm') }));
        expect(rotate).toHaveBeenLastCalledWith(
            clients.clients[0]?.rotate,
            expect.anything(),
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('deletes only on confirmation', async () => {
        renderForm(locale);

        await userEvent.click(await screen.findByRole('button', { name: t('delete') }));
        expect(screen.getByRole('alertdialog', { name: t('delete_title') })).toBeTruthy();
        expect(remove).not.toHaveBeenCalledWith(clients.clients[0]?.destroy, expect.anything());
        await userEvent.click(screen.getByRole('button', { name: t('delete_confirm') }));
        expect(remove).toHaveBeenLastCalledWith(
            clients.clients[0]?.destroy,
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('shows a new secret once, until it is put away', async () => {
        const shown = {
            name: 'Nightly',
            client_id: 'oauth_abc',
            secret: 'oauth_cs_geheim',
            token_url: 'http://x/oauth/token',
        };
        setPage(locale, {}, { client_secret: shown });
        render(
            <Form
                account={account}
                access={access}
                super_admin={false}
                confirmation={confirmation}
                action="/administration/service-accounts/1"
                back="/administration/service-accounts"
                clients={clients}
            />,
        );

        expect(await screen.findByText(t('shown_title'))).toBeTruthy();
        expect(screen.getByText('oauth_cs_geheim')).toBeTruthy();
        expect(screen.getByText('http://x/oauth/token')).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: t('done') }));

        expect(screen.queryByText('oauth_cs_geheim')).toBeNull();
    });

    it('offers nothing to change to whoever may not, saying why', async () => {
        renderForm(locale, {
            clients: { create: null, clients: clients.clients.map((client) => ({ ...client, rotate: null })) },
        });
        expect(await screen.findByText(t('hint_without_mcp'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('new') })).toBeNull();
        expect(screen.queryByRole('button', { name: t('rotate') })).toBeNull();
        expect(screen.getByRole('button', { name: t('delete') })).toBeTruthy();
        cleanup();

        renderForm(locale, {
            account: { ...account, locked: true, lacking: ['MCP'] },
            clients: {
                create: null,
                clients: clients.clients.map((client) => ({ ...client, rotate: null, destroy: null })),
            },
        });
        expect(await screen.findByText(t('hint_locked'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('rotate') })).toBeNull();
        expect(screen.queryByRole('button', { name: t('delete') })).toBeNull();
    });
});

describe.each(locales)('service-accounts/Form without OAuth (%s)', (locale) => {
    it('has no client section in a build without OAuth', async () => {
        renderForm(locale, { clients: undefined });

        expect(await screen.findByText(text(locale, 'app.service_accounts.tokens_title'))).toBeTruthy();
        expect(screen.queryByText(text(locale, 'app.oauth_clients.title'))).toBeNull();
    });
});
