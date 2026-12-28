import { render, screen } from '@testing-library/react';
import { expect, it } from 'vite-plus/test';

import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from '@/components/ui/dialog';

import { locales, setPage, text } from '../page';

it.each(locales)('names the close button of the footer in %s', (locale) => {
    setPage(locale);

    render(
        <Dialog defaultOpen>
            <DialogContent showCloseButton={false}>
                <DialogTitle>Note</DialogTitle>
                <DialogDescription>Saved.</DialogDescription>
                <DialogFooter showCloseButton />
            </DialogContent>
        </Dialog>,
    );

    expect(screen.getByRole('button', { name: text(locale, 'Close') })).toBeDefined();
});

// The close button sits over the corner of the dialog: a long title would run under it.
it.each([true, false])('indents the title only beside a close button: %s', (showCloseButton) => {
    render(
        <Dialog defaultOpen>
            <DialogContent showCloseButton={showCloseButton}>
                <DialogTitle>Delete “Ada Lovelace, Countess of Lovelace”?</DialogTitle>
                <DialogDescription>Gone for good.</DialogDescription>
            </DialogContent>
        </Dialog>,
    );

    expect(screen.getByRole('dialog').className.includes('**:data-[slot=dialog-title]:pr-8')).toBe(showCloseButton);
});
