import { render, screen } from '@testing-library/react';
import { expect, it } from 'vite-plus/test';

import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet';

import { setPage } from '../page';

// The close button sits over the corner of the sheet: a long title would run under it.
it.each([true, false])('indents the title only beside a close button: %s', (showCloseButton) => {
    setPage('en');

    render(
        <Sheet defaultOpen>
            <SheetContent showCloseButton={showCloseButton}>
                <SheetHeader>
                    <SheetTitle>Conversation with Ada Lovelace, Countess of Lovelace</SheetTitle>
                    <SheetDescription>Everyone in it.</SheetDescription>
                </SheetHeader>
            </SheetContent>
        </Sheet>,
    );

    expect(screen.getByRole('dialog').className.includes('**:data-[slot=sheet-title]:pr-8')).toBe(showCloseButton);
});
