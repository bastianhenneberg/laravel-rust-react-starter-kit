import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { expect, it } from 'vite-plus/test';

import { ConfirmDialog } from '@/components/confirm-dialog';

import { setPage, text } from '../page';

// Our dialogs open from a button of the page rather than from a trigger of their own, so Radix has nothing to give
// the focus back to: without help it ends on the page itself, and a keyboard user starts again from the top.
function DeleteNote() {
    const [open, setOpen] = useState(false);

    return (
        <>
            <button type="button" onClick={() => setOpen(true)}>
                Delete note
            </button>
            <ConfirmDialog
                open={open}
                title="Delete the note?"
                description="It is gone for good."
                cancel="Cancel"
                confirm="Delete"
                processing={false}
                onCancel={() => setOpen(false)}
                onConfirm={() => setOpen(false)}
            />
        </>
    );
}

it.each([
    ['Escape', (user: ReturnType<typeof userEvent.setup>) => user.keyboard('{Escape}')],
    [
        'Cancel',
        (user: ReturnType<typeof userEvent.setup>) => user.click(screen.getByRole('button', { name: 'Cancel' })),
    ],
    [
        'the close button',
        (user: ReturnType<typeof userEvent.setup>) =>
            user.click(screen.getByRole('button', { name: text('en', 'app.close') })),
    ],
])('gives the focus back to the button that opened it after %s', async (_, close) => {
    setPage('en');
    const user = userEvent.setup();
    render(<DeleteNote />);
    const opener = screen.getByRole('button', { name: 'Delete note' });

    await user.click(opener);
    expect(screen.getByRole('dialog', { name: 'Delete the note?' })).toBeTruthy();
    expect(document.activeElement).not.toBe(opener);

    await close(user);

    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(opener);
});

it('asks as an alert dialog where the change destroys, and as a dialog otherwise', () => {
    setPage('en');
    const dialog = (destructive: boolean) => (
        <ConfirmDialog
            open
            title="Delete the note?"
            description="It is gone for good."
            cancel="Cancel"
            confirm="Delete"
            destructive={destructive}
            processing={false}
            onCancel={() => {}}
            onConfirm={() => {}}
        />
    );

    const { rerender } = render(dialog(true));
    expect(screen.getByRole('alertdialog', { name: 'Delete the note?' })).toBeTruthy();

    rerender(dialog(false));
    expect(screen.getByRole('dialog', { name: 'Delete the note?' })).toBeTruthy();
});
