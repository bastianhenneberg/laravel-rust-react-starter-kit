import { type TranslationKey } from '@/lib/i18n';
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
    const t = (key: TranslationKey) => text(locale, key, { name: user.name });
    const superAdmin = () => screen.getByRole('switch', { name: t('Super admin'), hidden: true });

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
        expect(screen.getByText(t('You cannot change your own account here.'))).toBeTruthy();
    });

    it('says what granting means and grants only on confirmation, with no password of its own', async () => {
        renderForm(false);

        await userEvent.click(superAdmin());

        const dialog = screen.getByRole('dialog', { name: t('Make :name a super admin?') });
        expect(
            within(dialog).getByText(
                t(
                    ':name will then be able to change the modules, design and sign-in of this installation and see every user.',
                ),
            ),
        ).toBeTruthy();
        expect(within(dialog).queryByLabelText({ de: 'Passwort', en: 'Password' }[locale])).toBeNull();
        expect(post).not.toHaveBeenCalled();
        await userEvent.click(within(dialog).getByRole('button', { name: t('Confirm') }));

        expect(post).toHaveBeenCalledWith(action, {}, expect.anything());
    });

    it('revokes on confirmation', async () => {
        renderForm(true);

        await userEvent.click(superAdmin());

        const dialog = screen.getByRole('dialog', { name: t('Take super admin from :name?') });
        expect(superAdmin().getAttribute('aria-checked')).toBe('true');
        await userEvent.click(within(dialog).getByRole('button', { name: t('Confirm') }));

        expect(remove).toHaveBeenCalledWith(action, expect.objectContaining({ data: {} }));
    });

    it('changes nothing when canceled', async () => {
        renderForm(false);

        await userEvent.click(superAdmin());
        await userEvent.click(screen.getByRole('button', { name: t('Cancel') }));

        expect(screen.queryByRole('dialog')).toBeNull();
        expect(superAdmin().getAttribute('aria-checked')).toBe('false');
        expect(post).not.toHaveBeenCalled();
        expect(remove).not.toHaveBeenCalled();
    });
});

describe.each(locales)('users/Form never verified account (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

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

        expect(screen.getByText(t('Not verified'))).toBeTruthy();
        expect(
            screen.getByText(
                t(
                    'Switched off before a password was chosen. Switching the account on sends the address a new link to choose one. Only then does it count as verified.',
                ),
            ),
        ).toBeTruthy();
    });

    it('says that a switched on account waits for its password and sends the link again', async () => {
        renderForm(false, true);

        expect(screen.getByText(t('Not verified'))).toBeTruthy();
        expect(
            screen.getByText(t('Activated. Waiting for a password to be chosen through the link in the email.')),
        ).toBeTruthy();
        expect(
            screen.queryByText(
                t(
                    'Switched off before a password was chosen. Switching the account on sends the address a new link to choose one. Only then does it count as verified.',
                ),
            ),
        ).toBeNull();

        await userEvent.click(screen.getByRole('button', { name: t('Send the link again') }));

        expect(post).toHaveBeenCalledWith(passwordLink, {}, expect.objectContaining({ preserveScroll: true }));
    });

    it('offers no new link before the account is switched on', () => {
        renderForm(false);

        expect(screen.queryByRole('button', { name: t('Send the link again') })).toBeNull();
    });

    it('says nothing of the kind for a verified account', () => {
        renderForm(true);

        expect(screen.queryByText(t('Not verified'))).toBeNull();
        expect(
            screen.queryByText(
                t(
                    'Switched off before a password was chosen. Switching the account on sends the address a new link to choose one. Only then does it count as verified.',
                ),
            ),
        ).toBeNull();
    });
});

describe.each(locales)('users/Form two-factor reset (%s)', (locale) => {
    const t = (key: TranslationKey, replace: Record<string, string> = {}) =>
        text(locale, key, { name: user.name, ...replace });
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

        expect(screen.getByText(t('Off'))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('Reset') })).toBeNull();
    });

    it('never offers to reset the own account', () => {
        renderForm({ since, reset: null });

        expect(
            screen.getByText(t('On since :date', { date: new Date(since).toLocaleDateString(locale) })),
        ).toBeTruthy();
        expect(screen.getByText(t("You can't reset your own account here, only in your profile."))).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('Reset') })).toBeNull();
    });

    it('resets only on confirmation, after saying what happens', async () => {
        const user = renderForm({ since, reset: resetAction });

        await user.click(screen.getByRole('button', { name: t('Reset') }));
        expect(screen.getByRole('alertdialog', { name: t('Reset two-factor sign-in of :name?') })).toBeTruthy();
        expect(
            screen.getByText(
                t(
                    ":name will be signed out on every device and sign in with the password alone until it's set up again. :name gets an email about it.",
                ),
            ),
        ).toBeTruthy();
        expect(remove).not.toHaveBeenCalled();
        await user.click(screen.getByRole('button', { name: t('Reset') }));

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
    const t = (key: TranslationKey) => text(locale, key);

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

        expect(
            screen.getByText(
                t(
                    "This account holds permissions you don't. You can look at it; only someone holding at least the same may change it.",
                ),
            ),
        ).toBeTruthy();
        const lacking = new Intl.ListFormat(locale).format(['Manage roles', 'Use MCP']);
        expect(screen.getByText(text(locale, 'You lack: :permissions.', { permissions: lacking }))).toBeTruthy();
        expect(
            screen.getByText(
                t(
                    'Tip: give full administrators the Administrator role. It gains every new permission by itself, so they all stay equally strong.',
                ),
            ),
        ).toBeTruthy();
        expect(screen.getByLabelText(t('Name')).closest('fieldset')?.disabled).toBe(true);
        expect(screen.queryByRole('button', { name: t('Save') })).toBeNull();
        expect(screen.getByRole('link', { name: t('Cancel') })).toBeTruthy();
    });
});

describe.each(locales)('users/Form active box (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

    const form = (is_active: boolean) => (
        <Form
            user={{ ...user, is_active }}
            access={access}
            confirmation={confirmation}
            super_admin={null}
            action="/administration/users/2"
            back="/administration/users"
        />
    );

    function renderForm(is_active = true) {
        setPage(locale);
        return render(form(is_active));
    }

    it('sends is_active as false when unticked, as a box sends nothing unticked', async () => {
        renderForm();

        await userEvent.click(screen.getByRole('checkbox', { name: t('Active') }));
        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/users/2',
            expect.objectContaining({ is_active: false }),
            expect.anything(),
        );
    });

    // Someone may have switched the account off while the form was open: a box left as it was keeps it so.
    it.each([0, 2])('leaves is_active out when the box is as it was, clicked %s times', async (clicks) => {
        renderForm();

        for (let click = 0; click < clicks; click++) {
            await userEvent.click(screen.getByRole('checkbox', { name: t('Active') }));
        }
        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

        expect(put).toHaveBeenLastCalledWith('/administration/users/2', expect.anything(), expect.anything());
        expect(put.mock.lastCall?.[1]).not.toHaveProperty('is_active');
    });

    it('sends is_active as true when ticked on an account that was off', async () => {
        renderForm(false);

        await userEvent.click(screen.getByRole('checkbox', { name: t('Active') }));
        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

        expect(put).toHaveBeenLastCalledWith(
            '/administration/users/2',
            expect.objectContaining({ is_active: true }),
            expect.anything(),
        );
    });

    it('leaves is_active out when a refused save brings the account switched off meanwhile', async () => {
        const { rerender } = renderForm();

        rerender(form(false));
        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

        expect(put).toHaveBeenLastCalledWith('/administration/users/2', expect.anything(), expect.anything());
        expect(put.mock.lastCall?.[1]).not.toHaveProperty('is_active');
    });

    it('sends empty lists when nothing is ticked, as unticked boxes send nothing', async () => {
        renderForm();

        await userEvent.click(screen.getByRole('button', { name: t('Save') }));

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

        await userEvent.click(screen.getByRole('button', { name: text(locale, 'Save') }));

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
    const t = (key: TranslationKey) => text(locale, key, { name: user.name });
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

        expect(screen.queryByRole('button', { name: t('Delete account') })).toBeNull();
    });

    it('deletes only on confirmation, after saying what goes', async () => {
        const events = renderForm(destroy);

        await events.click(screen.getByRole('button', { name: t('Delete account') }));
        const dialog = screen.getByRole('alertdialog', { name: t('Delete “:name”?') });
        expect(within(dialog).getByText(user.delete_hint)).toBeTruthy();
        expect(remove).not.toHaveBeenCalledWith(destroy, expect.anything());
        await events.click(screen.getByRole('button', { name: t('Delete') }));

        expect(remove).toHaveBeenCalledWith(destroy, expect.objectContaining({ data: {} }));
    });
});

describe.each(locales)('users/Form MCP tokens (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);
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

        expect(
            await screen.findByText(
                t('This account’s personal tokens for MCP clients. Revoking one ends its access right away.'),
            ),
        ).toBeTruthy();
        expect(screen.getByRole('link', { name: t('What this account’s tokens changed') }).getAttribute('href')).toBe(
            log,
        );
    });

    it('has no token section in a build without MCP', () => {
        renderForm();

        expect(
            screen.queryByText(
                t('This account’s personal tokens for MCP clients. Revoking one ends its access right away.'),
            ),
        ).toBeNull();
        expect(screen.queryByRole('link', { name: t('What this account’s tokens changed') })).toBeNull();
    });
});
