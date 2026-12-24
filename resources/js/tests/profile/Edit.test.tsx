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
    const t = (key: string, replace?: Record<string, string>) => text(locale, `app.email_change.${key}`, replace);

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

        expect(screen.queryByText(t('confirm_first'))).toBeNull();
        expect(confirming()).toBeNull();

        const email = screen.getByLabelText(text(locale, 'auth.login.email'));
        await userEvent.clear(email);
        await userEvent.type(email, 'neu@example.com');

        expect(screen.getByText(t('confirm_first'))).toBeTruthy();
        expect(confirming()).toBeTruthy();

        await userEvent.clear(email);
        await userEvent.type(email, 'Anna@Example.com');

        expect(screen.queryByText(t('confirm_first'))).toBeNull();
        expect(confirming()).toBeNull();
    });

    it('asks nothing more once the password is confirmed', async () => {
        renderEdit(null, { ...unconfirmed, confirmed: true });

        const email = screen.getByLabelText(text(locale, 'auth.login.email'));
        await userEvent.clear(email);
        await userEvent.type(email, 'neu@example.com');

        expect(screen.queryByText(t('confirm_first'))).toBeNull();
        expect(document.getElementById('confirm_password')).toBeNull();
    });

    it('shows the address waiting for its link, which goes again or gets discarded', async () => {
        renderEdit('neu@example.com');

        expect(screen.getByText(t('pending_label', { email: 'neu@example.com' }))).toBeTruthy();

        await userEvent.click(screen.getByRole('button', { name: t('resend') }));
        expect(post).toHaveBeenCalledWith(
            { url: '/profile/email', method: 'post' },
            {},
            expect.objectContaining({ preserveScroll: true }),
        );

        await userEvent.click(screen.getByRole('button', { name: t('discard') }));
        expect(remove).toHaveBeenCalledWith(
            { url: '/profile/email', method: 'delete' },
            expect.objectContaining({ preserveScroll: true }),
        );
    });

    it('shows the address in use again once the new one waits', async () => {
        renderEdit();
        const email = screen.getByLabelText(text(locale, 'auth.login.email'));
        await userEvent.clear(email);
        await userEvent.type(email, 'neu@example.com');

        rerenderAfterSaving('neu@example.com');

        expect((screen.getByLabelText(text(locale, 'auth.login.email')) as HTMLInputElement).value).toBe(
            'anna@example.com',
        );
        expect(screen.queryByText(t('password_hint'))).toBeNull();
    });

    it('says under the buttons when the link went just now', () => {
        const wait = t('mail_throttled', { seconds: '42' });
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

        expect(screen.queryByRole('button', { name: t('resend') })).toBeNull();
    });
});

const agents = '/oauth/connections';

describe.each(locales)('profile/Edit security (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.profile.${key}`);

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
        expect(screen.getByRole('link', { name: t('security_open') }).getAttribute('href')).toBe(security);
        expect(screen.getByText(t('security_hint'))).toBeTruthy();
        expect(screen.queryByText(t('security_hint_mcp'))).toBeNull();
        expect(screen.queryByRole('link', { name: t('agents_open') })).toBeNull();
        cleanup();

        renderEdit({
            tokens: [],
            actions: [],
            areas: [],
            lifetimes: [90],
            enabled: true,
            action: '/profile/mcp-tokens',
        });
        expect(screen.getByText(t('security_hint_mcp'))).toBeTruthy();
        expect(screen.queryByText(t('security_hint'))).toBeNull();
        expect((await screen.findByRole('link', { name: t('agents_open') })).getAttribute('href')).toBe(agents);
        expect(screen.getByText(t('agents_hint'))).toBeTruthy();
    });

    it('offers no agents in a build without OAuth, and the tokens all the same', async () => {
        renderEdit(
            {
                tokens: [],
                actions: [],
                areas: [{ name: 'profile', label: 'app.mcp.areas.profile', preselected: true, closed: false }],
                lifetimes: [90],
                enabled: true,
                action: '/profile/mcp-tokens',
            },
            false,
        );
        expect(screen.getByText(t('security_hint_mcp'))).toBeTruthy();
        expect(await screen.findByRole('button', { name: messages[locale]['mcp-access.tokens.new'] })).toBeTruthy();
        expect(screen.queryByRole('link', { name: t('agents_open') })).toBeNull();
    });
});

describe.each(locales)('profile/Edit language (%s)', (locale) => {
    const t = (key: string) => text(locale, `app.profile.${key}`);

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
        expect(screen.getByRole('radio', { name: t('browser') })).toBeTruthy();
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
        expect(screen.queryAllByText(t('language'))).toHaveLength(0);
        expect(screen.queryByRole('radio', { name: t('browser') })).toBeNull();
    });
});

describe.each(locales)('profile/Edit deleting the account (%s)', (locale) => {
    const t = (key: string, replace?: Record<string, string>) => text(locale, `app.profile.${key}`, replace);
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
        await events.click(screen.getByRole('button', { name: t('delete') }));

        expect(document.getElementById('confirm_password')).toBeTruthy();
        expect(screen.queryByRole('alertdialog')).toBeNull();
    });

    it('deletes only once the address of the account is typed', async () => {
        const events = renderEdit(confirmed);

        await events.click(screen.getByRole('button', { name: t('delete') }));
        const dialog = screen.getByRole('alertdialog', { name: t('delete_title') });
        expect(within(dialog).getByText(deleteHint)).toBeTruthy();
        const confirm = within(dialog).getByRole('button', { name: t('delete_confirm') });
        expect(confirm.hasAttribute('disabled')).toBe(true);

        await events.type(
            within(dialog).getByLabelText(t('delete_type', { email: 'anna@example.com' })),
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
