import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { messages } from '@/vendor/mcp-access/i18n';
import { type OwnTokens } from '@/wayfinder/pages';
import { cleanup, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import Edit from '@/pages/profile/Edit';

const security = '/profile/security';
const deleteHint = 'Your account and your tokens are gone for good.';
const unconfirmed = { action: '/profile/confirm-password', confirmed: false, needs_code: false, passkey: null };
const post = vi.spyOn(router, 'post');
const remove = vi.spyOn(router, 'delete');
const put = vi.spyOn(router, 'put');

describe.each(locales)('profile/Edit address (%s)', (locale) => {
    const t = (key: TranslationKey, replace?: Record<string, string>) => text(locale, key, replace);

    const page = (pending_email: string | null, confirmation = unconfirmed) => (
        <Edit
            profile={{
                name: 'Anna',
                email: 'anna@example.com',
                pending_email,
                locale,
                appearance: 'system',
                avatar: null,
            }}
            security={security}
            delete_hint={deleteHint}
            confirmation={confirmation}
        />
    );
    let rerender: (ui: React.ReactNode) => void;

    function renderEdit(pending_email: string | null = null, confirmation = unconfirmed) {
        setPage(locale, { locales: ['de', 'en'] });
        ({ rerender } = render(page(pending_email, confirmation)));
    }

    // The same page receiving the props after saving, as Inertia hands them over.
    function rerenderAfterSaving(pending_email: string) {
        rerender(page(pending_email));
    }

    it('asks to confirm the password only once the address changes', async () => {
        renderEdit();
        const confirming = () => document.getElementById('confirm_password');

        expect(screen.queryByText(t('A new address needs your confirmed password.'))).toBeNull();
        expect(confirming()).toBeNull();

        const email = screen.getByLabelText(text(locale, 'Email address'));
        await userEvent.clear(email);
        await userEvent.type(email, 'neu@example.com');

        expect(screen.getByText(t('A new address needs your confirmed password.'))).toBeTruthy();
        expect(confirming()).toBeTruthy();

        await userEvent.clear(email);
        await userEvent.type(email, 'Anna@Example.com');

        expect(screen.queryByText(t('A new address needs your confirmed password.'))).toBeNull();
        expect(confirming()).toBeNull();
    });

    it('asks nothing more once the password is confirmed', async () => {
        renderEdit(null, { ...unconfirmed, confirmed: true });

        const email = screen.getByLabelText(text(locale, 'Email address'));
        await userEvent.clear(email);
        await userEvent.type(email, 'neu@example.com');

        expect(screen.queryByText(t('A new address needs your confirmed password.'))).toBeNull();
        expect(document.getElementById('confirm_password')).toBeNull();
    });

    it('shows the address waiting for its link, which goes again or gets discarded', async () => {
        renderEdit('neu@example.com');

        expect(screen.getByText(t('Awaiting confirmation: :email', { email: 'neu@example.com' }))).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: t('Send the link again') }));
        expect(post).toHaveBeenCalledWith(
            { url: '/profile/email', method: 'post' },
            {},
            expect.objectContaining({ preserveScroll: true }),
        );

        await userEvent.click(screen.getByRole('button', { name: t('Discard change') }));
        expect(remove).toHaveBeenCalledWith(
            { url: '/profile/email', method: 'delete' },
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('shows the address in use again once the new one waits', async () => {
        renderEdit();
        const email = screen.getByLabelText(text(locale, 'Email address'));
        await userEvent.clear(email);
        await userEvent.type(email, 'neu@example.com');

        rerenderAfterSaving('neu@example.com');

        expect((screen.getByLabelText(text(locale, 'Email address')) as HTMLInputElement).value).toBe(
            'anna@example.com',
        );
        expect(screen.queryByText(t('A new address needs your confirmed password.'))).toBeNull();
    });

    it('says under the buttons when the link went just now', () => {
        const wait = t('Just sent. Please try again in :seconds s.', { seconds: '42' });
        setPage(locale, {
            locales: ['de', 'en'],
            auth: { user: { name: 'Anna', avatar: null } },
            errors: { pending_email: wait },
        });
        render(page('neu@example.com'));

        expect(screen.getByText(wait)).toBeTruthy();
    });

    it('shows nothing waiting without a new address', () => {
        renderEdit();

        expect(screen.queryByRole('button', { name: t('Send the link again') })).toBeNull();
    });
});

const agents = '/oauth/connections';

describe.each(locales)('profile/Edit security (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

    // A build without MCP, or someone who may not use it, gets neither prop; a build without OAuth no `agents`.
    function renderEdit(mcp?: OwnTokens, withAgents = true) {
        setPage(locale, { locales: ['de', 'en'] });
        render(
            <Edit
                profile={{
                    name: 'Anna',
                    email: 'anna@example.com',
                    pending_email: null,
                    locale,
                    appearance: 'system',
                    avatar: null,
                }}
                security={security}
                delete_hint={deleteHint}
                confirmation={unconfirmed}
                {...(mcp ? { mcp } : {})}
                {...(mcp && withAgents ? { agents } : {})}
            />,
        );
    }

    it('leads to the security page, saying that a new password ends MCP tokens only to those who may use MCP', async () => {
        renderEdit();
        expect(screen.getByRole('link', { name: t('Open security') }).getAttribute('href')).toBe(security);
        expect(
            screen.getByText(t("Password, two-factor sign-in, signed-in devices and your account's log.")),
        ).toBeTruthy();
        expect(
            screen.queryByText(
                t(
                    "Password, two-factor sign-in, signed-in devices and your account's log. A new password ends your MCP access.",
                ),
            ),
        ).toBeNull();
        expect(screen.queryByRole('link', { name: t('Open connected agents') })).toBeNull();
        cleanup();

        renderEdit({
            tokens: [],
            actions: [],
            areas: [],
            lifetimes: [90],
            enabled: true,
            action: '/profile/mcp-tokens',
        });
        expect(
            screen.getByText(
                t(
                    "Password, two-factor sign-in, signed-in devices and your account's log. A new password ends your MCP access.",
                ),
            ),
        ).toBeTruthy();
        expect(
            screen.queryByText(t("Password, two-factor sign-in, signed-in devices and your account's log.")),
        ).toBeNull();
        expect((await screen.findByRole('link', { name: t('Open connected agents') })).getAttribute('href')).toBe(
            agents,
        );
        expect(
            screen.getByText(
                t(
                    'Agents such as Claude Code that you connected in the browser. See what each may do, and disconnect it.',
                ),
            ),
        ).toBeTruthy();
    });

    it('offers no agents in a build without OAuth, and the tokens all the same', async () => {
        renderEdit(
            {
                tokens: [],
                actions: [],
                areas: [{ name: 'profile', label: 'Profile', preselected: true, closed: false }],
                lifetimes: [90],
                enabled: true,
                action: '/profile/mcp-tokens',
            },
            false,
        );
        expect(
            screen.getByText(
                t(
                    "Password, two-factor sign-in, signed-in devices and your account's log. A new password ends your MCP access.",
                ),
            ),
        ).toBeTruthy();
        expect(await screen.findByRole('button', { name: messages[locale]['mcp-access.tokens.new'] })).toBeTruthy();
        expect(screen.queryByRole('link', { name: t('Open connected agents') })).toBeNull();
    });
});

describe.each(locales)('profile/Edit language (%s)', (locale) => {
    const t = (key: TranslationKey) => text(locale, key);

    function renderEdit(offered: string[], localeSwitcher: boolean) {
        setPage(locale, { locales: offered, localeSwitcher });
        render(
            <Edit
                profile={{
                    name: 'Anna',
                    email: 'anna@example.com',
                    pending_email: null,
                    locale: null,
                    appearance: 'system',
                    avatar: null,
                }}
                security={security}
                delete_hint={deleteHint}
                confirmation={unconfirmed}
            />,
        );
    }

    it('offers the languages when there is a choice', () => {
        renderEdit(['de', 'en'], true);
        expect(screen.getByRole('radio', { name: t('Same as the browser') })).toBeTruthy();
        expect(screen.getByRole('radio', { name: 'Deutsch' })).toBeTruthy();
        expect(screen.getByRole('radio', { name: 'English' })).toBeTruthy();
    });

    it('names an added language in its own words', () => {
        renderEdit(['de', 'en', 'fr'], true);
        expect(screen.getByRole('radio', { name: 'Français' })).toBeTruthy();
    });

    it('shows a tag the browser cannot name as it is', () => {
        renderEdit(['en', 'en-u-ca-gregory'], true);
        expect(screen.getByRole('radio', { name: 'en-u-ca-gregory' })).toBeTruthy();
        expect(screen.getByRole('radio', { name: 'English' })).toBeTruthy();
    });

    // A page prefetched before the change would come from Inertia's cache in the old language, or without texts at
    // all, as the server sends them once for each language.
    it('forgets the prefetched pages once the language is saved', async () => {
        const flushAll = vi.spyOn(router, 'flushAll').mockImplementation(() => undefined);
        renderEdit(['de', 'en'], true);

        await userEvent.click(screen.getByRole('radio', { name: 'English' }));
        const section = screen.getByRole('radio', { name: 'English' }).closest('form');
        await userEvent.click(within(section as HTMLElement).getByRole('button'));

        const options = put.mock.lastCall?.[2];
        expect(flushAll).not.toHaveBeenCalled();
        options?.onSuccess?.({} as never);
        expect(flushAll).toHaveBeenCalledOnce();
    });

    it('hides the choice when there is only one language', () => {
        renderEdit(['en'], false);
        expect(screen.queryAllByText(t('Language'))).toHaveLength(0);
        expect(screen.queryByRole('radio', { name: t('Same as the browser') })).toBeNull();
    });
});

describe.each(locales)('profile/Edit deleting the account (%s)', (locale) => {
    const t = (key: TranslationKey, replace?: Record<string, string>) => text(locale, key, replace);
    const confirmed = { ...unconfirmed, confirmed: true };

    function renderEdit(confirmation = unconfirmed) {
        setPage(locale, { locales: ['de', 'en'] });
        render(
            <Edit
                profile={{
                    name: 'Anna',
                    email: 'anna@example.com',
                    pending_email: null,
                    locale,
                    appearance: 'system',
                    avatar: null,
                }}
                security={security}
                delete_hint={deleteHint}
                confirmation={confirmation}
            />,
        );

        return userEvent.setup();
    }

    it('asks for the password first, once someone wants to delete', async () => {
        const events = renderEdit();

        expect(document.getElementById('confirm_password')).toBeNull();
        await events.click(screen.getByRole('button', { name: t('Delete account') }));

        expect(document.getElementById('confirm_password')).toBeTruthy();
        expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('deletes only once the address of the account is typed', async () => {
        const events = renderEdit(confirmed);

        await events.click(screen.getByRole('button', { name: t('Delete account') }));
        const dialog = screen.getByRole('alertdialog', { name: t('Delete your account?') });
        expect(within(dialog).getByText(deleteHint)).toBeTruthy();
        const confirm = within(dialog).getByRole('button', { name: t('Delete my account') });
        expect(confirm.hasAttribute('disabled')).toBe(true);

        await events.type(
            within(dialog).getByLabelText(t('Type :email to confirm.', { email: 'anna@example.com' })),
            'Anna@Example.com',
        );
        expect(confirm.hasAttribute('disabled')).toBe(false);
        await events.click(confirm);

        expect(remove).toHaveBeenCalledWith(
            '/profile',
            expect.objectContaining({ data: { email: 'Anna@Example.com' } }),
        );
    });
});
