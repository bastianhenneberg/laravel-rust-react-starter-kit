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

    expect(screen.getByRole('button', { name: text(locale, 'app.close') })).toBeDefined();
});
