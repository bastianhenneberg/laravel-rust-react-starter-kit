import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { act, cleanup, render, screen } from '@testing-library/react';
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
const confirmation = {
    action: '/profile/confirm-password',
    confirmed: false,
    needs_code: false,
    passkey: null,
    providers: null,
    code: null,
};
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
    const t = (key: TranslationKey) => text(locale, key, { name: account.name });

    it('starts a new account switched on, without the super admin box for others', () => {
        renderForm(locale, { account: null });

        expect(screen.getByRole('heading', { name: t('New service account') })).toBeTruthy();
        expect(screen.getByRole('checkbox', { name: t('Active') }).getAttribute('aria-checked')).toBe('true');
        expect(screen.queryByRole('checkbox', { name: t('May act as super admin') })).toBeNull();
        expect(screen.queryByText(t('MCP tokens'))).toBeNull();
    });

    it('offers the super admin box to a super admin only', () => {
        renderForm(locale, { super_admin: true });

        expect(screen.getByRole('checkbox', { name: t('May act as super admin') })).toBeTruthy();
        expect(
            screen.getByText(
                t(
                    'Only a super admin sets this. Even then a token acts as one only when its Super admin area was ticked.',
                ),
            ),
        ).toBeTruthy();
    });

    it('shows the account’s tokens, its log, and deletes it only on confirmation', async () => {
        renderForm(locale);

        expect(await screen.findByText(t('MCP tokens'))).toBeTruthy();
        expect(screen.getByRole('link', { name: t('This service account’s log') }).getAttribute('href')).toBe(
            account.mcp_log,
        );
        expect(screen.getByRole('heading', { name: t('Log') })).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: t('Delete service account') }));
        expect(screen.getByRole('alertdialog', { name: t('Delete “:name”?') })).toBeTruthy();
        expect(remove).not.toHaveBeenCalled();

        await userEvent.click(screen.getByRole('button', { name: t('Delete') }));
        expect(remove).toHaveBeenCalledWith(account.destroy, expect.anything());
    });

    it('lets whoever holds less only look', async () => {
        renderForm(locale, {
            account: { ...account, locked: true, lacking: ['MCP'], mcp: { ...account.mcp, may_issue: false } },
        });

        expect(
            screen.getByText(
                text(
                    locale,
                    "This account holds permissions you don't. You can look at it; only someone holding at least the same may change it.",
                ),
            ),
        ).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('Save') })).toBeNull();
        expect(screen.queryByRole('button', { name: t('Delete service account') })).toBeNull();
        expect(screen.getByRole('textbox', { name: t('Name') }).closest('fieldset')?.disabled).toBe(true);
        // ...nor is offered a token they can't make.
        expect(await screen.findByText(t('This service account’s tokens.'))).toBeTruthy();
        expect(
            screen.queryByText(
                t(
                    'This service account’s tokens. You confirm a new token with your own password, and it is shown only once.',
                ),
            ),
        ).toBeNull();
    });

    it('offers a new token only to whoever may use MCP, saying why not', async () => {
        const newToken = { name: messages[locale]['mcp-access.tokens.new'] };
        renderForm(locale);
        expect(await screen.findByRole('button', newToken)).toBeTruthy();
        cleanup();

        renderForm(locale, { account: { ...account, mcp: { ...account.mcp, may_issue: false } } });

        expect(
            await screen.findByText(
                t('This service account’s tokens. Only someone who may use MCP themselves creates a new one.'),
            ),
        ).toBeTruthy();
        expect(screen.queryByRole('button', newToken)).toBeNull();
        expect(screen.getByRole('button', { name: t('Save') })).toBeTruthy();
    });

    it('offers no new token to an account whose rights open no area, saying why', async () => {
        const newToken = { name: messages[locale]['mcp-access.tokens.new'] };
        renderForm(locale, { account: { ...account, mcp: { ...account.mcp, areas: [] } } });

        expect(
            await screen.findByText(
                t(
                    'This service account’s tokens. Its roles and permissions open no MCP area, so a token would reach nothing: give it a role or a permission in an area first.',
                ),
            ),
        ).toBeTruthy();
        expect(
            screen.queryByText(
                t(
                    'This service account’s tokens. You confirm a new token with your own password, and it is shown only once.',
                ),
            ),
        ).toBeNull();
        expect(screen.queryByRole('button', newToken)).toBeNull();
    });
});

describe.each(locales)('service-accounts/Form active box (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);
    const put = vi.spyOn(router, 'put');

    it.each([
        [false, 'unticked'],
        [true, 'ticked'],
    ])('sends is_active as %s when %s, as a box sends nothing unticked', async (active) => {
        renderForm(locale, { account: { ...account, is_active: !active } });

        await userEvent.click(screen.getByRole('checkbox', { name: t('Active') }));
        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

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

        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/service-accounts/1',
            expect.not.objectContaining({ current_password: expect.anything() }),
            expect.anything(),
        );
    });

    it('sends everything of a new account, unticked boxes too', async () => {
        const post = vi.spyOn(router, 'post');
        renderForm(locale, { account: null, action: '/administration/service-accounts' });

        await userEvent.type(screen.getByLabelText(t('Name')), 'Import');
        await userEvent.click(screen.getByRole('checkbox', { name: t('Active') }));
        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

        expect(post).toHaveBeenLastCalledWith(
            '/administration/service-accounts',
            {
                name: 'Import',
                description: '',
                is_active: false,
                may_act_as_super_admin: false,
                roles: [],
                permissions: [],
            },
            expect.anything(),
        );
    });

    it.each([
        [false, 'unticked'],
        [true, 'ticked'],
    ])('sends the super admin box as %s when %s', async (acting) => {
        renderForm(locale, { super_admin: true, account: { ...account, may_act_as_super_admin: !acting } });

        await userEvent.click(screen.getByRole('checkbox', { name: t('May act as super admin') }));
        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/service-accounts/1',
            expect.objectContaining({ may_act_as_super_admin: acting }),
            expect.anything(),
        );
    });
});

describe.each(locales)('service-accounts/Form sends only what was changed (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);
    const put = vi.spyOn(router, 'put');
    const manageUsers = { name: 'administration.users', label: 'Manage users' } as const;
    const shown = {
        ...access,
        roles: [
            { id: 3, name: 'Vertrieb', permissions: [] },
            { id: 4, name: 'Support', permissions: [] },
        ],
        direct: [manageUsers.name],
        groups: [{ label: 'Administration', permissions: [manageUsers] }],
    };
    const form = (edited: Partial<EditedAccount> | null = {}, assigned = [3], action = '/service-accounts/1') => {
        setPage(locale);
        return (
            <Form
                account={edited && { ...account, ...edited }}
                access={{ ...shown, assigned }}
                super_admin
                confirmation={confirmation}
                action={action}
                back="/administration/service-accounts"
            />
        );
    };
    const sent = () => put.mock.lastCall?.[1];
    const save = () => userEvent.click(screen.getByRole('button', { name: t('Save') }));
    const field = (label: TranslationKey) => screen.getByLabelText(t(label)) as HTMLInputElement;
    const box = (name: string) => screen.getByRole('checkbox', { name });
    const notice = () =>
        screen.queryByText(t("Someone changed this account meanwhile. What you didn't change shows how it is now."));

    it('sends nothing when nothing was changed, also with a description of several lines', async () => {
        render(form({ description: 'Liest die\nWarenwirtschaft' }));

        await save();

        expect(sent()).toEqual({});
    });

    it.each(['\n', '\r\n', '\r'])('takes no line break the fields drop for a change (%j)', async (lineBreak) => {
        render(form({ name: `Waren${lineBreak}wirtschaft`, description: `Liest${lineBreak}alles` }));

        await userEvent.click(screen.getByRole('checkbox', { name: t('Active') }));
        await save();

        expect(sent()).toEqual({ is_active: false });
    });

    it.each(['\n', '\r\n', '\r'])('keeps the lines of a description that is changed (%j)', async (lineBreak) => {
        render(form({ description: `Liest die${lineBreak}Warenwirtschaft` }));
        expect(field('Description').value).toBe('Liest die\nWarenwirtschaft');

        await userEvent.type(field('Description'), '{Enter}jede Nacht');
        await save();

        expect(sent()).toEqual({ description: 'Liest die\nWarenwirtschaft\njede Nacht' });
    });

    it('sends each change alone, an emptied description too', async () => {
        render(form());

        await userEvent.type(field('Name'), ' 2');
        await save();
        expect(sent()).toEqual({ name: 'Import 2' });

        await userEvent.clear(field('Description'));
        await save();
        expect(sent()).toEqual({ name: 'Import 2', description: '' });
    });

    it('sends the roles and permissions with what it showed, once changed', async () => {
        render(form());

        await userEvent.click(box('Support'));
        await userEvent.click(box(text(locale, manageUsers.label)));
        await save();

        expect(sent()).toEqual({
            roles: ['3', '4'],
            roles_seen: ['3'],
            permissions: [],
            permissions_seen: [manageUsers.name],
        });
    });

    // A refused save brings the account as it is now: Vera renamed it, switched it off, let it act as a super admin
    // and swapped its roles while someone typed a description and ticked nothing but Vertrieb away.
    it('shows the new state where nothing was changed, keeps what was entered, and says so', async () => {
        const { rerender } = render(form());
        await userEvent.type(field('Description'), '!');
        await userEvent.click(box('Vertrieb'));
        expect(notice()).toBeNull();

        rerender(form({ name: 'Export', is_active: false, may_act_as_super_admin: true }, [3, 4]));
        await act(async () => {});

        expect(notice()).toBeTruthy();
        expect(field('Name').value).toBe('Export');
        expect(field('Description').value).toBe('Liest die Warenwirtschaft!');
        const ticked = [t('Active'), t('May act as super admin'), 'Vertrieb', 'Support'].map((name) =>
            box(name).getAttribute('aria-checked'),
        );
        expect(ticked).toEqual(['false', 'true', 'false', 'true']);
        await save();
        expect(sent()).toEqual({ description: 'Liest die Warenwirtschaft!', roles: ['4'], roles_seen: ['3', '4'] });
    });

    it('shows the new name and description where what was typed was taken back', async () => {
        const { rerender } = render(form());
        for (const label of ['Name', 'Description'] as const) {
            await userEvent.type(field(label), 'x{Backspace}');
        }

        rerender(form({ name: 'Export', description: 'Schreibt Rechnungen' }));
        await act(async () => {});

        expect(field('Name').value).toBe('Export');
        expect(field('Description').value).toBe('Schreibt Rechnungen');
        await save();
        expect(sent()).toEqual({});
    });

    it('starts anew on the page of the account it set up, which nobody else changed', async () => {
        const { rerender } = render(form(null, [], '/service-accounts'));
        await userEvent.type(field('Name'), 'Neu');

        rerender(form({ name: 'Neu' }));
        await act(async () => {});

        expect(notice()).toBeNull();
        await save();
        expect(sent()).toEqual({});
    });
});

describe.each(locales)('service-accounts/Form clients (%s)', (locale) => {
    const t = (key: TranslationKey, name = 'Nightly') => text(locale, key, { name });
    const rotate = vi.spyOn(router, 'put');
    const post = vi.spyOn(router, 'post');

    it('lists the clients and makes a new one with its name', async () => {
        renderForm(locale);

        expect(await screen.findByText(t('Clients'))).toBeTruthy();
        expect(
            screen.getByText(
                t(
                    'Programs that get tokens with a secret, without a browser, through OAuth’s client credentials. You confirm your access first, and a secret is shown only once.',
                ),
            ),
        ).toBeTruthy();
        expect(screen.getAllByText('oauth_abc').length).toBeGreaterThan(0);

        await userEvent.click(screen.getByRole('button', { name: t('New client') }));
        const create = screen.getByRole('button', { name: t('Create') });
        expect(create.hasAttribute('disabled')).toBe(true);
        await userEvent.type(screen.getByRole('textbox', { name: t('Name') }), 'Backup');
        await userEvent.click(create);

        expect(post).toHaveBeenLastCalledWith(
            clients.create,
            { name: 'Backup' },
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('gives a new secret only on confirmation', async () => {
        renderForm(locale);

        await userEvent.click(await screen.findByRole('button', { name: t('New secret') }));
        expect(screen.getByRole('alertdialog', { name: t('New secret for “:name”?') })).toBeTruthy();
        expect(rotate).not.toHaveBeenCalled();
        await userEvent.click(screen.getByRole('button', { name: t('Create new secret') }));
        expect(rotate).toHaveBeenLastCalledWith(
            clients.clients[0]?.rotate,
            expect.anything(),
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('deletes only on confirmation', async () => {
        renderForm(locale);

        await userEvent.click(await screen.findByRole('button', { name: t('Delete') }));
        expect(screen.getByRole('alertdialog', { name: t('Delete “:name”?') })).toBeTruthy();
        expect(remove).not.toHaveBeenCalledWith(clients.clients[0]?.destroy, expect.anything());
        await userEvent.click(screen.getByRole('button', { name: t('Delete') }));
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

        expect(await screen.findByText(t('The secret of “:name”'))).toBeTruthy();
        expect(screen.getByText('oauth_cs_geheim')).toBeTruthy();
        expect(screen.getByText('http://x/oauth/token')).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: t('Done') }));

        expect(screen.queryByText('oauth_cs_geheim')).toBeNull();
    });

    it('offers nothing to change to whoever may not, saying why', async () => {
        renderForm(locale, {
            clients: { create: null, clients: clients.clients.map((client) => ({ ...client, rotate: null })) },
        });
        expect(
            await screen.findByText(
                t(
                    'Programs that get tokens with a secret, without a browser. Only someone who may use MCP themselves creates one or gives it a new secret.',
                ),
            ),
        ).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('New client') })).toBeNull();
        expect(screen.queryByRole('button', { name: t('New secret') })).toBeNull();
        expect(screen.getByRole('button', { name: t('Delete') })).toBeTruthy();
        cleanup();

        renderForm(locale, {
            account: { ...account, locked: true, lacking: ['MCP'] },
            clients: {
                create: null,
                clients: clients.clients.map((client) => ({ ...client, rotate: null, destroy: null })),
            },
        });
        expect(await screen.findByText(t('Programs that get tokens with a secret, without a browser.'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('New secret') })).toBeNull();
        expect(screen.queryByRole('button', { name: t('Delete') })).toBeNull();
    });
});

describe.each(locales)('service-accounts/Form without OAuth (%s)', (locale) => {
    it('has no client section in a build without OAuth', async () => {
        renderForm(locale, { clients: undefined });

        expect(await screen.findByText(text(locale, 'MCP tokens'))).toBeTruthy();
        expect(screen.queryByText(text(locale, 'Clients'))).toBeNull();
    });
});
