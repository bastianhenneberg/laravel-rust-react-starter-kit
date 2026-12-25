import { UserMenuContent } from '@/components/user-menu-content';
import { DropdownMenu, DropdownMenuContent } from '@/components/ui/dropdown-menu';
import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vite-plus/test';

const visit = vi.spyOn(router, 'visit');

// A visit that isn't a GET makes `syncDocumentWithPage` forget the pages prefetched for the user who signs out.
it.each(locales)('signs out with a POST (%s)', async (locale) => {
    setPage(locale);
    render(
        <DropdownMenu open>
            <DropdownMenuContent>
                <UserMenuContent
                    user={{ name: 'Anna', email: 'anna@example.com', avatar: null, appearance: 'system' }}
                />
            </DropdownMenuContent>
        </DropdownMenu>,
    );

    await userEvent.click(screen.getByText(text(locale, 'Log out')));

    expect(visit).toHaveBeenCalledWith('/logout', expect.objectContaining({ method: 'post' }));
});
