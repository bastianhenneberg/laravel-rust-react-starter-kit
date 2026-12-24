import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import Form from '@/pages/users/Form';
import { type EditedUser, type UserMcpTokens } from '@/wayfinder/pages';

const user: EditedUser = {
    name: 'Ada Lovelace',
    email: 'ada@example.com',
    is_active: true,
    verified: true,
    avatar: null,
    password_link: null,
    two_factor: { since: null, reset: null },
    locked: false,
    lacking: [],
    destroy: null,
    delete_hint: 'The account and its tokens are gone at once.',
};
const access = { roles: [], assigned: [], direct: [], groups: [], switched_off: [] };
const confirmation = { action: '/profile/confirm-password', confirmed: true, needs_code: false, passkey: null };
const action = '/administration/users/2/super-admin';
const post = vi.spyOn(router, 'post');
const put = vi.spyOn(router, 'put');
const passwordLink = '/administration/users/2/password-link';
const remove = vi.spyOn(router, 'delete');
const resetAction = '/administration/users/2/two-factor';

describe.each(locales)('users/Form super admin switch (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.users.${key}`, { name: user.name });
    const superAdmin = () => screen.getByRole('switch', { name: t('super_admin'), hidden: true });

    function renderForm(granted: boolean, own = false) {
        setPage(locale);
        render(
            <Form
                user={user}
                access={access}
                confirmation={confirmation}
                super_admin={{ granted, own, action }}
                action="/administration/users/2"
                back="/administration/users"
            />,
        );
    }

    it('locks the switch on the own account and says why', () => {
        renderForm(true, true);

        expect(superAdmin().hasAttribute('disabled')).toBe(true);
        expect(superAdmin().getAttribute('aria-describedby')).toBe('super_admin_own');
        expect(screen.getByText(t('super_admin_own'))).toBeTruthy();
    });

    it('says what granting means and grants only on confirmation, with no password of its own', async () => {
        renderForm(false);

        await userEvent.click(superAdmin());

        const dialog = screen.getByRole('dialog', { name: t('super_admin_grant') });
        expect(within(dialog).getByText(t('super_admin_grant_hint'))).toBeTruthy();
        expect(within(dialog).queryByLabelText(text(locale, 'authentication.confirm.password'))).toBeNull();
        expect(post).not.toHaveBeenCalled();
        await userEvent.click(within(dialog).getByRole('button', { name: t('super_admin_confirm') }));

        expect(post).toHaveBeenCalledWith(action, {}, expect.anything());
    });

    it('revokes on confirmation', async () => {
        renderForm(true);

        await userEvent.click(superAdmin());

        const dialog = screen.getByRole('dialog', { name: t('super_admin_revoke') });
        expect(superAdmin().getAttribute('aria-checked')).toBe('true');
        await userEvent.click(within(dialog).getByRole('button', { name: t('super_admin_confirm') }));

        expect(remove).toHaveBeenCalledWith(action, expect.objectContaining({ data: {} }));
    });

    it('changes nothing when canceled', async () => {
        renderForm(false);

        await userEvent.click(superAdmin());
        await userEvent.click(screen.getByRole('button', { name: t('cancel') }));

        expect(screen.queryByRole('dialog')).toBeNull();
        expect(superAdmin().getAttribute('aria-checked')).toBe('false');
        expect(post).not.toHaveBeenCalled();
        expect(remove).not.toHaveBeenCalled();
    });
});

describe.each(locales)('users/Form never verified account (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.users.${key}`);

    function renderForm(verified: boolean, is_active = false) {
        setPage(locale);
        render(
            <Form
                user={{ ...user, is_active, verified, password_link: is_active && !verified ? passwordLink : null }}
                access={access}
                confirmation={confirmation}
                super_admin={null}
                action="/administration/users/2"
                back="/administration/users"
            />,
        );
    }

    it('marks it and says what switching it on does', () => {
        renderForm(false);

        expect(screen.getByText(t('unverified'))).toBeTruthy();
        expect(screen.getByText(t('unverified_hint'))).toBeTruthy();
    });

    it('says that a switched on account waits for its password and sends the link again', async () => {
        renderForm(false, true);

        expect(screen.getByText(t('unverified'))).toBeTruthy();
        expect(screen.getByText(t('awaiting_password'))).toBeTruthy();
        expect(screen.queryByText(t('unverified_hint'))).toBeNull();

        await userEvent.click(screen.getByRole('button', { name: t('password_link_send') }));

        expect(post).toHaveBeenCalledWith(passwordLink, {}, expect.objectContaining({ preserveScroll: true }));
    });

    it('offers no new link before the account is switched on', () => {
        renderForm(false);

        expect(screen.queryByRole('button', { name: t('password_link_send') })).toBeNull();
    });

    it('says nothing of the kind for a verified account', () => {
        renderForm(true);

        expect(screen.queryByText(t('unverified'))).toBeNull();
        expect(screen.queryByText(t('unverified_hint'))).toBeNull();
    });
});

describe.each(locales)('users/Form two-factor reset (%s)', (locale) => {
    const t = (key: string, replace: Record<string, string> = {}) =>
        text(locale, `app.users.two_factor.${key}`, { name: user.name, ...replace });
    const since = '2026-12-03T10:00:00Z';

    function renderForm(twoFactor: { since: string | null; reset: string | null }) {
        setPage(locale);
        render(
            <Form
                user={{ ...user, two_factor: twoFactor }}
                access={access}
                confirmation={confirmation}
                super_admin={null}
                action="/administration/users/2"
                back="/administration/users"
            />,
        );

        return userEvent.setup();
    }

    it('shows it off without a way to reset', () => {
        renderForm({ since: null, reset: null });

        expect(screen.getByText(t('off'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('reset_button') })).toBeNull();
    });

    it('never offers to reset the own account', () => {
        renderForm({ since, reset: null });

        expect(screen.getByText(t('on', { date: new Date(since).toLocaleDateString(locale) }))).toBeTruthy();
        expect(screen.getByText(t('own'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('reset_button') })).toBeNull();
    });

    it('resets only on confirmation, after saying what happens', async () => {
        const user = renderForm({ since, reset: resetAction });

        await user.click(screen.getByRole('button', { name: t('reset_button') }));
        expect(screen.getByRole('alertdialog', { name: t('reset_title') })).toBeTruthy();
        expect(screen.getByText(t('reset_body'))).toBeTruthy();
        expect(remove).not.toHaveBeenCalled();
        await user.click(screen.getByRole('button', { name: t('confirm') }));

        expect(remove).toHaveBeenCalledWith(resetAction, expect.objectContaining({ data: {} }));
    });
});

describe.each(locales)('users/Form without a password (%s)', (locale) => {
    it('asks a new account and an existing one for no password: the owner chooses it through the link', () => {
        setPage(locale);
        const props = { access, confirmation, super_admin: null, back: '/administration/users' };
        const { container, unmount } = render(<Form user={null} action="/administration/users" {...props} />);
        expect(container.querySelector('input[type="password"]:not([autocomplete="current-password"])')).toBeNull();
        expect(container.querySelector('#password')).toBeNull();
        unmount();

        const edited = render(<Form user={user} action="/administration/users/2" {...props} />);
        expect(edited.container.querySelector('#password')).toBeNull();
    });
});

describe.each(locales)('users/Form of a stronger account (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.users.${key}`);

    it('only shows it, and says why', () => {
        setPage(locale);
        render(
            <Form
                user={{ ...user, locked: true, lacking: ['Manage roles', 'Use MCP'] }}
                access={access}
                confirmation={confirmation}
                super_admin={null}
                action="/administration/users/2"
                back="/administration/users"
            />,
        );

        expect(screen.getByText(t('locked'))).toBeTruthy();
        const lacking = new Intl.ListFormat(locale).format(['Manage roles', 'Use MCP']);
        expect(screen.getByText(text(locale, 'app.users.locked_lacking', { permissions: lacking }))).toBeTruthy();
        expect(screen.getByText(t('locked_tip'))).toBeTruthy();
        expect(screen.getByLabelText(t('name')).closest('fieldset')?.disabled).toBe(true);
        expect(screen.queryByRole('button', { name: t('save') })).toBeNull();
        expect(screen.getByRole('link', { name: t('cancel') })).toBeTruthy();
    });
});

describe.each(locales)('users/Form active box (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.users.${key}`);

    function renderForm() {
        setPage(locale);
        render(
            <Form
                user={user}
                access={access}
                confirmation={confirmation}
                super_admin={null}
                action="/administration/users/2"
                back="/administration/users"
            />,
        );
    }

    it.each([
        [false, 'unticked'],
        [true, 'ticked'],
    ])('sends is_active as %s when %s, as a box sends nothing unticked', async (active) => {
        renderForm();

        if (!active) {
            await userEvent.click(screen.getByRole('checkbox', { name: t('active') }));
        }
        await userEvent.click(screen.getByRole('button', { name: t('save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/users/2',
            expect.objectContaining({ is_active: active }),
            expect.anything(),
        );
    });

    it('sends empty lists when nothing is ticked, as unticked boxes send nothing', async () => {
        renderForm();

        await userEvent.click(screen.getByRole('button', { name: t('save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/users/2',
            expect.objectContaining({ roles: [], permissions: [] }),
            expect.anything(),
        );
    });
});

describe.each(locales)('users/Form access confirmation (%s)', (locale) => {
    function renderForm(confirmed: boolean) {
        render(
            <Form
                user={user}
                access={access}
                confirmation={{ ...confirmation, confirmed }}
                super_admin={null}
                action="/administration/users/2"
                back="/administration/users"
            />,
        );
    }

    it('confirms the password apart from the form, which sends none, and shows why a save was refused', async () => {
        // As the server words it, in the language of the request, so the page shows it as it comes.
        const refused = 'Confirm your password first.';
        setPage(locale, { errors: { confirmation: refused } });
        renderForm(false);

        const password = document.getElementById('confirm_password') as HTMLInputElement;
        expect(password.autocomplete).toBe('current-password');
        expect(password.closest('form')?.querySelector('#name')).toBeNull();
        expect(screen.getByText(refused)).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'app.users.save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/users/2',
            expect.not.objectContaining({ current_password: expect.anything() }),
            expect.anything(),
        );
    });

    it('asks for no password once it is confirmed', () => {
        setPage(locale);
        renderForm(true);

        expect(document.getElementById('confirm_password')).toBeNull();
    });
});

describe.each(locales)('users/Form deleting (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.users.${key}`, { name: user.name });
    const destroy = '/administration/users/2';

    function renderForm(deletable: string | null) {
        setPage(locale);
        render(
            <Form
                user={{ ...user, destroy: deletable }}
                access={access}
                confirmation={confirmation}
                super_admin={null}
                action="/administration/users/2"
                back="/administration/users"
            />,
        );

        return userEvent.setup();
    }

    it('offers nothing for an account the administrator may not delete', () => {
        renderForm(null);

        expect(screen.queryByRole('button', { name: t('delete') })).toBeNull();
    });

    it('deletes only on confirmation, after saying what goes', async () => {
        const events = renderForm(destroy);

        await events.click(screen.getByRole('button', { name: t('delete') }));
        const dialog = screen.getByRole('alertdialog', { name: t('delete_title') });
        expect(within(dialog).getByText(user.delete_hint)).toBeTruthy();
        expect(remove).not.toHaveBeenCalledWith(destroy, expect.anything());
        await events.click(screen.getByRole('button', { name: t('delete_confirm') }));

        expect(remove).toHaveBeenCalledWith(destroy, expect.objectContaining({ data: {} }));
    });
});

describe.each(locales)('users/Form MCP tokens (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.users.${key}`);
    const log = '/administration/mcp/actions?holder=user%3A2';

    function renderForm(mcpTokens?: UserMcpTokens) {
        setPage(locale);
        render(
            <Form
                user={user}
                access={access}
                confirmation={confirmation}
                super_admin={null}
                action="/administration/users/2"
                back="/administration/users"
                {...(mcpTokens ? { mcp_tokens: mcpTokens } : {})}
            />,
        );
    }

    it('lists the tokens and links their log in a build with MCP', async () => {
        renderForm({ tokens: [], log });

        expect(await screen.findByText(t('mcp_tokens_hint'))).toBeTruthy();
        expect(screen.getByRole('link', { name: t('mcp_log') }).getAttribute('href')).toBe(log);
    });

    it('has no token section in a build without MCP', () => {
        renderForm();

        expect(screen.queryByText(t('mcp_tokens_hint'))).toBeNull();
        expect(screen.queryByRole('link', { name: t('mcp_log') })).toBeNull();
    });
});
